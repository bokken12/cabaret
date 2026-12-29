use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use cabaret_types::{
    Actor, ChangeId, ChangeIdRef, Error, FileVersion, Identity, NamedChange, RepoPath, Result, RevisionId,
    SharedConfig, TimestampS, TreeId, WorkspaceId, WorkspaceIdRef,
    safeguard::{Safeguard, SafeguardKind},
};
use elsa::{FrozenBTreeMap, FrozenVec};
use gix::{
    Repository,
    actor::Signature,
    bstr::{BString, ByteSlice},
    lock::Marker,
    objs::Commit,
    refs::{FullName, TargetRef, transaction::PreviousValue},
};
use nonempty_collections::{NEBTreeSet, NEVec, NonEmptyIterator};

pub(crate) mod archive;
mod change;
mod log;
mod merge;
mod obligations;
mod store;
mod submodule;
mod tree;
mod workspace;

pub use change::{Change, Landed, Logged, Memos, Queue};
pub use store::{ChangeOp, Store};
pub use tree::pathspec_search;
pub use workspace::{Status, Workspace};

/// Work for after a transaction's refs are written; see [`Transaction::defer`].
type Deferred = Box<dyn for<'txn> FnOnce(&'txn Transaction<'txn>) -> Result<()>>;

/// A bound on the objects a transaction keeps, as it reads the same commits and trees many times over.
const OBJECT_CACHE_BYTES: usize = 64 * 1024 * 1024;

// TODO-someday(joel): impl !Send + !Sync for TransactionContext
// TODO-someday(joel): rename `TransactionContext` -> `Transaction`?
// TODO(joel): each ref is read when first asked for, so another transaction's write to several
// can be seen half applied; think about giving a transaction a single consistent view.
/// One transaction's view of the repository, holding its changes' locks
pub struct Transaction<'txn> {
    pub repo: Repository,
    /// Opened when first asked for, `None` where the repository has none.
    commit_graph: OnceCell<Option<gix::commitgraph::Graph>>,
    memos: &'txn Memos,
    actor: &'txn Actor,
    changes: FrozenBTreeMap<ChangeId, Box<Change<'txn>>>,
    logs: FrozenBTreeMap<ChangeId, Box<Logged>>,
    tips: RefCell<BTreeMap<ChangeId, RevisionId>>,
    workspaces: FrozenBTreeMap<WorkspaceId, Box<Workspace<'txn>>>,
    // TODO-someday(jm): remove `allowed_safeguards`?
    allowed_safeguards: &'txn BTreeSet<SafeguardKind>,
    violated_safeguards: FrozenVec<Box<Safeguard>>,
    deferred: RefCell<Vec<Deferred>>,
    _locks: Vec<Marker>,
}

impl fmt::Debug for Transaction<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransactionContext").field("git_dir", &self.repo.git_dir()).finish_non_exhaustive()
    }
}

/// The commit `reference` leads to. Failing for want of an object, it says whether `repo` opened
/// anew has it, which tells one that is gone from one `repo` lost sight of as git repacked.
pub(crate) fn peeled(repo: &Repository, reference: gix::Reference<'_>) -> Result<RevisionId> {
    let target = reference.target().try_id().map(ToOwned::to_owned);
    match (reference.into_fully_peeled_id(), target) {
        (Ok(id), _) => Ok(RevisionId(id.detach())),
        (Err(error), Some(target)) if error.is_not_found() => {
            let found = match gix::open(repo.git_dir())?.has_object(target) {
                true => "has it",
                false => "lacks it too",
            };
            Err(format!("{error}; the repository opened anew {found}"))?
        }
        (Err(error), _) => Err(error)?,
    }
}

impl<'txn> Transaction<'txn> {
    pub fn new(
        mut repo: Repository,
        memos: &'txn Memos,
        actor: &'txn Actor,
        locks: Vec<Marker>,
        allowed_safeguards: &'txn BTreeSet<SafeguardKind>,
    ) -> Self {
        repo.object_cache_size_if_unset(OBJECT_CACHE_BYTES);
        Self {
            repo,
            commit_graph: OnceCell::new(),
            memos,
            actor,
            changes: FrozenBTreeMap::new(),
            logs: FrozenBTreeMap::new(),
            tips: RefCell::new(BTreeMap::new()),
            workspaces: FrozenBTreeMap::new(),
            allowed_safeguards,
            violated_safeguards: FrozenVec::new(),
            deferred: RefCell::new(Vec::new()),
            _locks: locks,
        }
    }

    /// Checks `safeguard`. If not allowed, the transaction will fail.
    pub fn check(&self, safeguard: Safeguard) {
        if !self.allowed_safeguards.contains(&SafeguardKind::from(&safeguard)) {
            self.violated_safeguards.push(Box::new(safeguard));
        }
    }

    pub fn check_owner(&'txn self, change_id: &ChangeIdRef) -> Result<()> {
        let you = self.identity()?;
        let owners = &self.change(change_id)?.owners;
        if !owners.contains(&you) {
            self.check(Safeguard::NonOwner { you, owners: owners.clone() });
        }
        Ok(())
    }

    pub fn confirm(&self) -> Result<()> {
        let refused = self.violated_safeguards.iter().cloned().collect();
        if let Some(refused) = NEVec::try_from_vec(refused) {
            Err(Error::Refused(refused))?;
        }
        Ok(())
    }

    /// Run `action` once the transaction's refs are written, still under its locks. Nothing
    /// undoes those writes if it fails, so whatever could refuse it belongs in the transaction's
    /// body. This is how a transaction writes to workspaces, whose files no ref edit covers.
    pub fn defer(&self, action: impl for<'a> FnOnce(&'a Transaction<'a>) -> Result<()> + 'static) {
        self.deferred.borrow_mut().push(Box::new(action));
    }

    pub(crate) fn run_deferred(&'txn self) -> Result<()> {
        for action in self.deferred.take() {
            action(self)?;
        }
        Ok(())
    }

    /// `change_id` as committed when first asked for. Its whole log is folded for this; see
    /// [`Self::tip`] for its tip alone, and [`Self::logged`] for one that may have no branch.
    pub fn change(&'txn self, change_id: &ChangeIdRef) -> Result<&'txn Change<'txn>> {
        if let Some(change) = self.changes.get(change_id) {
            return Ok(change);
        }
        Ok(self.changes.insert(change_id.to_owned(), Box::new(Change::load(self, change_id)?)))
    }

    /// Where `change_id`'s branch points; `None` without one here.
    pub fn branch(&self, change_id: &ChangeIdRef) -> Result<Option<RevisionId>> {
        self.pointed(&change_id.branch_ref())
    }

    /// Where `change_id`'s branch on origin pointed when last fetched; `None` without one there.
    pub fn origin_branch(&self, change_id: &ChangeIdRef) -> Result<Option<RevisionId>> {
        self.pointed(&change_id.origin_branch_ref())
    }

    /// [`Self::branch`], or without one [`Self::origin_branch`]: a branch is only here while it has
    /// something origin's does not, or a workspace holds it.
    pub fn branch_or_origin(&self, change_id: &ChangeIdRef) -> Result<Option<RevisionId>> {
        Ok(match self.branch(change_id)? {
            Some(branch) => Some(branch),
            None => self.origin_branch(change_id)?,
        })
    }

    /// The commit the ref `name` points at, if there is one.
    pub fn pointed(&self, name: &FullName) -> Result<Option<RevisionId>> {
        let Some(reference) = self.repo.try_find_reference(name)? else { return Ok(None) };
        Ok(Some(peeled(&self.repo, reference)?))
    }

    /// Where archiving left `change_id`, whatever has become of its branch, or for an open change
    /// where its branch pointed when first asked for: origin's, for one with no branch here.
    pub fn tip(&'txn self, change_id: &ChangeIdRef) -> Result<RevisionId> {
        if let Some(&tip) = self.tips.borrow().get(change_id) {
            return Ok(tip);
        }
        let logged = self.logged(change_id)?;
        let tip = match logged.archive_tip.filter(|_| logged.archived) {
            Some(tip) => tip,
            None => self.branch_or_origin(change_id)?.ok_or_else(|| format!("{change_id} has no branch"))?,
        };
        self.tips.borrow_mut().insert(change_id.to_owned(), tip);
        Ok(tip)
    }

    /// What `change_id`'s log said of it when first asked for, but that one whose branch has been
    /// pushed past where archiving left it is open; see [`Self::pushed_past`].
    pub fn logged(&'txn self, change_id: &ChangeIdRef) -> Result<&'txn Logged> {
        if let Some(logged) = self.logs.get(change_id) {
            return Ok(logged);
        }
        let mut logged = Logged::load(self, change_id)?;
        if logged.archived
            && let Some(branch) = self.branch_or_origin(change_id)?
        {
            logged.archived = !self.pushed_past(&logged, branch)?;
        }
        Ok(self.logs.insert(change_id.to_owned(), Box::new(logged)))
    }

    /// `change_id` with its title, which its log tells whether or not it has a branch.
    pub fn named(&'txn self, change_id: &ChangeIdRef) -> Result<NamedChange> {
        Ok(NamedChange { id: change_id.to_owned(), title: self.logged(change_id)?.title.clone() })
    }

    /// Each of `change_ids` with its title.
    pub fn all_named<'a>(
        &'txn self,
        change_ids: impl IntoIterator<Item = &'a ChangeId>,
    ) -> Result<BTreeSet<NamedChange>> {
        change_ids.into_iter().map(|change_id| self.named(change_id)).collect()
    }

    /// Whether origin's branch for the archived change `change_id` was pushed past where archiving
    /// left it.
    pub fn reopened_on_origin(&'txn self, change_id: &ChangeIdRef) -> Result<bool> {
        let logged = self.logged(change_id)?;
        match self.origin_branch(change_id)? {
            Some(branch) if logged.archived => self.pushed_past(logged, branch),
            _ => Ok(false),
        }
    }

    /// Whether `branch`, a branch of the archived change `logged`, has work on it that archiving
    /// did not know of, as when someone commits while another lands: commits in neither what was
    /// archived nor what took it in, here or on origin. An archive that does not say what it
    /// left is not told apart from its branch, so is never pushed past.
    pub fn pushed_past(&self, logged: &Logged, branch: RevisionId) -> Result<bool> {
        let Some(left) = logged.archive_tip else { return Ok(false) };
        if branch == left {
            return Ok(false);
        }
        for parent in logged.archived_into() {
            for parent in [self.branch(&parent)?, self.origin_branch(&parent)?].into_iter().flatten() {
                if self.is_predecessor(branch, parent)? {
                    return Ok(false);
                }
            }
        }
        Ok(!self.is_predecessor(branch, left)?)
    }

    /// `workspace_id`'s workspace as committed when first asked for.
    pub fn workspace(&'txn self, workspace_id: WorkspaceIdRef<'_>) -> Result<&'txn Workspace<'txn>> {
        if let Some(workspace) = self.workspaces.get(&workspace_id.into_owned()) {
            return Ok(workspace);
        }
        Ok(self.workspaces.insert(workspace_id.into_owned(), Box::new(Workspace::load(self, workspace_id)?)))
    }

    /// Every local branch is a change, whether or not anything has been logged about it, and so is
    /// every archived change whose log says where it was left, which no longer needs its branch.
    /// So too, with a branch on origin alone, is an open change with a log, and a parent of one.
    /// One whose log is only in origin's archive is left out, still to be read by its id.
    pub fn changes(&'txn self) -> Result<BTreeSet<ChangeId>> {
        let mut changes = BTreeSet::new();
        for reference in self.repo.references()?.local_branches()? {
            changes.insert(reference?.name().shorten().to_str()?.parse()?);
        }
        for change_id in self.logs()? {
            let logged = self.logged(&change_id)?;
            if logged.archived {
                if logged.archive_tip.is_some() {
                    changes.insert(change_id);
                }
                continue;
            }
            for id in logged.parents.iter().chain([&change_id]) {
                if !changes.contains(id) && self.origin_branch(id)?.is_some() {
                    changes.insert(id.clone());
                }
            }
        }
        Ok(changes)
    }

    /// Every change with a log of its own here, so none that only origin's archive has.
    pub fn logs(&self) -> Result<Vec<ChangeId>> { changes_under(&self.repo, ChangeIdRef::LOG_REF_PREFIX) }

    /// Fail unless `change_id` has a branch, here or on origin, for a workspace to hold.
    pub fn check_branch(&self, change_id: &ChangeIdRef) -> Result<()> {
        if self.branch_or_origin(change_id)?.is_none() {
            Err(format!("{change_id} has no branch to check out"))?;
        }
        Ok(())
    }

    /// Give `change_id` a branch here if it has none, as a workspace needs to hold it.
    pub fn make_branch(&'txn self, change_id: &ChangeIdRef) -> Result<()> {
        if self.branch(change_id)?.is_none() {
            let tip = self.tip(change_id)?;
            self.repo.reference(change_id.branch_ref(), tip.0, PreviousValue::MustNotExist, "cabaret: check out")?;
        }
        Ok(())
    }

    /// The time before which a land, if not marked since, has gone quiet, as the config of the trunk
    /// has it.
    pub fn quiet_since(&'txn self) -> Result<TimestampS> {
        let trunk = self.default_branch()?;
        let config = match self.branch_or_origin(&trunk)? {
            Some(_) => self.change(&trunk)?.config()?,
            None => SharedConfig::default(),
        };
        Ok(days_ago(config.quiet_days))
    }

    /// `change_id` and every change it lands through.
    pub fn ancestors(&'txn self, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
        let mut ancestors = BTreeSet::new();
        let mut frontier = vec![change_id.to_owned()];
        while let Some(id) = frontier.pop() {
            if ancestors.insert(id.clone()) {
                frontier.extend(self.logged(&id)?.parents.iter().cloned());
            }
        }
        Ok(ancestors)
    }

    /// `changes` without any that is an ancestor of another of them.
    pub fn maximal_changes(&'txn self, changes: &BTreeSet<ChangeId>) -> Result<BTreeSet<ChangeId>> {
        let mut maximal = changes.clone();
        for change in changes {
            let mut ancestors = self.ancestors(change)?;
            ancestors.remove(change);
            maximal.retain(|kept| !ancestors.contains(kept));
        }
        Ok(maximal)
    }

    /// The branch changes target unless told otherwise: origin's HEAD, or without one whichever of
    /// `main` and `master` exists.
    pub fn default_branch(&self) -> Result<ChangeId> {
        if let Some(head) = self.repo.try_find_reference("refs/remotes/origin/HEAD")? {
            let TargetRef::Symbolic(target) = head.target() else { Err("origin/HEAD is not symbolic")? };
            let branch =
                target.as_bstr().strip_prefix(b"refs/remotes/origin/").ok_or("origin/HEAD is not on origin")?;
            return Ok(branch.to_str()?.parse()?);
        }
        let mut candidates = Vec::new();
        for name in ["main", "master"] {
            let branch: ChangeId = name.parse()?;
            if self.repo.try_find_reference(&branch.branch_ref())?.is_some() {
                candidates.push(branch);
            }
        }
        match candidates.as_slice() {
            [branch] => Ok(branch.clone()),
            [] => Err("no origin/HEAD, main, or master to be the default branch")?,
            [_, _, ..] => Err("both main and master exist; set origin/HEAD to pick the default branch")?,
        }
    }

    /// The commit `spec` names, in git's revision syntax.
    pub fn resolve(&self, spec: &str) -> Result<RevisionId> {
        Ok(RevisionId(self.repo.rev_parse_single(spec)?.object()?.peel_to_commit()?.id))
    }

    /// The identity this transaction acts as: its actor's.
    pub fn identity(&self) -> Result<Identity> {
        Ok(match self.actor {
            Actor::Committer => Identity(self.committer()?.email.to_string()),
            Actor::Authenticated(identity) | Actor::Viewer(identity) => identity.clone(),
        })
    }

    fn committer(&self) -> Result<gix::actor::SignatureRef<'_>> {
        Ok(self.repo.committer().ok_or("no git identity; set user.email")??)
    }

    /// Write a commit of `tree` on `parents` as this transaction's actor, without moving any ref.
    pub fn commit(&self, tree: TreeId, parents: Vec<RevisionId>, message: impl Into<BString>) -> Result<RevisionId> {
        let signature = match self.actor {
            Actor::Committer => self.committer()?.to_owned()?,
            // A viewer's only commits are what a workspace's files are diffed through, which no ref names.
            Actor::Authenticated(identity) | Actor::Viewer(identity) => {
                signature(identity, gix::date::Time::now_local_or_utc())
            }
        };
        write_commit(&self.repo, signature, tree, parents, message)
    }

    /// The change checked out in the current workspace; `None` outside any workspace or when HEAD
    /// is detached.
    pub fn current_change(&'txn self) -> Result<Option<ChangeId>> {
        let Some(workspace) = self.current_workspace()? else { return Ok(None) };
        Ok(self.workspace(workspace.to_ref())?.change().cloned())
    }

    /// `path` as `revision` has it, or `None` when no file is there. A submodule reads as the line
    /// git shows for it in diffs, since its commit is not in this repository.
    pub fn blob(&self, revision: RevisionId, path: &RepoPath) -> Result<Option<FileVersion>> {
        let tree = self.repo.find_commit(revision.0)?.tree()?;
        let Some(entry) = tree::entry(&tree, path.as_bstr())? else { return Ok(None) };
        let data = match entry.mode().is_commit() {
            true => format!("Subproject commit {}\n", entry.id()).into(),
            false => entry.object()?.try_into_blob()?.take_data().into(),
        };
        Ok(Some(FileVersion { mode: entry.mode(), data }))
    }

    /// Calls `visit` with every file `revision` has, links and submodules aside, one at a time so
    /// that no more than one is held.
    pub fn each_file(
        &self,
        revision: RevisionId,
        mut visit: impl FnMut(RepoPath, FileVersion) -> Result<()>,
    ) -> Result<()> {
        let mut entries = gix::traverse::tree::Recorder::default();
        self.repo.find_commit(revision.0)?.tree()?.traverse().depthfirst(&mut entries)?;
        for entry in entries.records.into_iter().filter(|entry| entry.mode.is_blob()) {
            let data = self.repo.find_blob(entry.oid)?.take_data().into();
            visit(RepoPath::from_bytes(entry.filepath.as_ref())?, FileVersion { mode: entry.mode, data })?;
        }
        Ok(())
    }

    /// The best common ancestors of `one` and `two`, none when they share no history. There are
    /// several when each has merged the same revisions apart from the other.
    pub fn merge_bases(&self, one: RevisionId, two: RevisionId) -> Result<BTreeSet<RevisionId>> {
        let key = [one.min(two), one.max(two)];
        let kept = self.memos.merge_bases.lock().expect("no holder panics").get(&key).cloned();
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let commit_graph = match self.commit_graph.get() {
            Some(opened) => opened,
            None => {
                let opened = self.repo.commit_graph_if_enabled()?;
                self.commit_graph.get_or_init(|| opened)
            }
        };
        let mut graph = self.repo.revision_graph(commit_graph.as_ref());
        let bases = self.repo.merge_bases_many_with_graph(one, &[two.0], &mut graph)?;
        let bases: BTreeSet<_> = bases.into_iter().map(|id| RevisionId(id.detach())).collect();
        self.memos.merge_bases.lock().expect("no holder panics").insert(key, bases.clone());
        Ok(bases)
    }

    pub fn is_predecessor(&self, predecessor: RevisionId, successor: RevisionId) -> Result<bool> {
        Ok(self.merge_bases(predecessor, successor)?.contains(&predecessor))
    }

    /// The members of `revisions` that precede no other member.
    pub fn maximal_revisions(&self, revisions: &NEBTreeSet<RevisionId>) -> Result<NEBTreeSet<RevisionId>> {
        let (&first, rest) = revisions.nonempty_iter().next();
        let mut maximal = NEBTreeSet::new(first);
        'revisions: for &revision in rest {
            for &kept in &maximal {
                if self.is_predecessor(revision, kept)? {
                    continue 'revisions;
                }
            }
            let mut next = NEBTreeSet::new(revision);
            for &kept in &maximal {
                if !self.is_predecessor(kept, revision)? {
                    next.insert(kept);
                }
            }
            maximal = next;
        }
        Ok(maximal)
    }
}

/// The time `days` days ago.
pub(crate) fn days_ago(days: u16) -> TimestampS { jiff::Timestamp::now().as_second() - i64::from(days) * 24 * 60 * 60 }

/// The changes named by the refs under `prefix`.
pub(crate) fn changes_under(repo: &Repository, prefix: &str) -> Result<Vec<ChangeId>> {
    let mut changes = Vec::new();
    for reference in repo.references()?.prefixed(prefix)? {
        let name = reference?.name().as_bstr().to_str()?.to_owned();
        changes.push(name.strip_prefix(prefix).expect("listed by this prefix").parse()?);
    }
    Ok(changes)
}

/// Write a commit of `tree` on `parents`, a function of the arguments alone, without moving any ref.
fn write_commit(
    repo: &Repository,
    signature: Signature,
    tree: TreeId,
    parents: impl IntoIterator<Item = RevisionId>,
    message: impl Into<BString>,
) -> Result<RevisionId> {
    let commit = Commit {
        tree: tree.0,
        parents: parents.into_iter().map(Into::into).collect(),
        author: signature.clone(),
        committer: signature,
        encoding: None,
        message: message.into(),
        extra_headers: Vec::new(),
    };
    Ok(RevisionId(repo.write_object(&commit)?.detach()))
}

/// `identity` as git records the author of a commit, named by the identity itself since nothing
/// else is known of them.
pub(crate) fn signature(identity: &Identity, time: gix::date::Time) -> Signature {
    Signature { name: identity.as_ref().into(), email: identity.as_ref().into(), time }
}
