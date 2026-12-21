use std::{cell::RefCell, collections::BTreeSet, fmt};

use cabaret_types::{
    Actor, ChangeId, ChangeIdRef, ChangeSnapshot, Error, FileVersion, Identity, RepoPath, Result, RevisionId, TreeId,
    WorkspaceId, WorkspaceIdRef,
    safeguard::{Safeguard, SafeguardKind},
};
use elsa::{FrozenBTreeMap, FrozenVec};
use gix::{
    Repository,
    bstr::{BString, ByteSlice},
    lock::Marker,
    objs::Commit,
    refs::TargetRef,
};
use nonempty_collections::{NEBTreeSet, NEVec, NonEmptyIterator};

use crate::{branch::Branch, metadata::Metadata, workspace::Workspace};

/// Work for after a transaction's refs are written; see [`Transaction::defer`].
type Deferred = Box<dyn for<'txn> FnOnce(&'txn Transaction<'txn>) -> Result<()>>;

// TODO-someday(joel): impl !Send + !Sync for TransactionContext
// TODO-someday(joel): rename `TransactionContext` -> `Transaction`?
// TODO(joel): each ref is read when first asked for, so another transaction's write to several
// can be seen half applied; think about giving a transaction a single consistent view.
/// One transaction's view of the repository, holding its resources' locks
pub struct Transaction<'txn> {
    pub repo: Repository,
    actor: &'txn Actor,
    metadata: FrozenBTreeMap<ChangeId, Box<Metadata<'txn>>>,
    branches: FrozenBTreeMap<ChangeId, Box<Branch<'txn>>>,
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

impl<'txn> Transaction<'txn> {
    pub fn new(
        repo: Repository,
        actor: &'txn Actor,
        locks: Vec<Marker>,
        allowed_safeguards: &'txn BTreeSet<SafeguardKind>,
    ) -> Self {
        Self {
            repo,
            actor,
            metadata: FrozenBTreeMap::new(),
            branches: FrozenBTreeMap::new(),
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
        let owners = &self.metadata(change_id)?.owners;
        if !owners.contains(&you) {
            self.check(Safeguard::NonOwner { you, owners: owners.clone() });
        }
        Ok(())
    }

    /// Parents in need of fixing make for a base and a landing target the change does not mean.
    pub fn check_parents_fixed(&self, metadata: &Metadata<'txn>) -> Result<()> {
        let fixed = metadata.fixed_parents()?;
        if fixed != metadata.parents {
            self.check(Safeguard::UnfixedParents { fixed });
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

    // TODO(joel): this shouldn't be necessary
    pub fn allows(&self, safeguard: &SafeguardKind) -> bool { self.allowed_safeguards.contains(safeguard) }

    /// `change_id`'s metadata as committed when first asked for.
    pub fn metadata(&'txn self, change_id: &ChangeIdRef) -> Result<&'txn Metadata<'txn>> {
        if let Some(metadata) = self.metadata.get(change_id) {
            return Ok(metadata);
        }
        Ok(self.metadata.insert(change_id.to_owned(), Box::new(Metadata::load(self, change_id)?)))
    }

    /// `change_id`'s branch as committed when first asked for.
    pub fn branch(&'txn self, change_id: &ChangeIdRef) -> Result<&'txn Branch<'txn>> {
        if let Some(branch) = self.branches.get(change_id) {
            return Ok(branch);
        }
        Ok(self.branches.insert(change_id.to_owned(), Box::new(Branch::load(self, change_id)?)))
    }

    /// `workspace_id`'s workspace as committed when first asked for.
    pub fn workspace(&'txn self, workspace_id: WorkspaceIdRef<'_>) -> Result<&'txn Workspace<'txn>> {
        if let Some(workspace) = self.workspaces.get(&workspace_id.into_owned()) {
            return Ok(workspace);
        }
        Ok(self.workspaces.insert(workspace_id.into_owned(), Box::new(Workspace::load(self, workspace_id)?)))
    }

    /// Every local branch is a change, whether or not anything has been logged about it.
    pub fn changes(&self) -> Result<Vec<ChangeId>> {
        let mut changes = Vec::new();
        for reference in self.repo.references()?.local_branches()? {
            changes.push(reference?.name().shorten().to_str()?.parse()?);
        }
        Ok(changes)
    }

    /// `change_id` and every change it lands through.
    pub fn ancestors(&'txn self, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
        let mut ancestors = BTreeSet::new();
        let mut frontier = vec![change_id.to_owned()];
        while let Some(id) = frontier.pop() {
            if ancestors.insert(id.clone()) {
                frontier.extend(self.metadata(&id)?.parents.iter().cloned());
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
            Actor::Authenticated(identity) => identity.clone(),
        })
    }

    fn committer(&self) -> Result<gix::actor::SignatureRef<'_>> {
        Ok(self.repo.committer().ok_or("no git identity; set user.email")??)
    }

    /// Write a commit of `tree` on `parents` as this transaction's actor, without moving any ref.
    pub fn commit(&self, tree: TreeId, parents: Vec<RevisionId>, message: impl Into<BString>) -> Result<RevisionId> {
        let signature = match self.actor {
            Actor::Committer => self.committer()?.to_owned()?,
            Actor::Authenticated(identity) => signature(identity, gix::date::Time::now_local_or_utc()),
        };
        let commit = Commit {
            tree: tree.0,
            parents: parents.into_iter().map(Into::into).collect(),
            author: signature.clone(),
            committer: signature,
            encoding: None,
            message: message.into(),
            extra_headers: Vec::new(),
        };
        Ok(RevisionId(self.repo.write_object(&commit)?.detach()))
    }

    /// The change checked out in the current workspace; `None` outside any workspace or when HEAD
    /// is detached.
    pub fn current_change(&'txn self) -> Result<Option<ChangeId>> {
        let Some(workspace) = self.current_workspace()? else { return Ok(None) };
        Ok(self.workspace(workspace.to_ref())?.change().cloned())
    }

    /// `path` as `revision` has it, or `None` when no file is there.
    pub fn blob(&self, revision: RevisionId, path: &RepoPath) -> Result<Option<FileVersion>> {
        let tree = self.repo.find_commit(revision.0)?.tree()?;
        let Some(entry) = tree.lookup_entry_by_path(path.as_ref())? else { return Ok(None) };
        Ok(Some(FileVersion { mode: entry.mode(), data: entry.object()?.try_into_blob()?.take_data().into() }))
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

    pub fn snapshot(&'txn self, change_id: &ChangeIdRef) -> Result<ChangeSnapshot> {
        Self::snapshot_of(self.metadata(change_id)?, self.branch(change_id)?)
    }

    /// `metadata` and `branch` read together, which are one change's.
    pub fn snapshot_of(metadata: &Metadata<'txn>, branch: &Branch<'txn>) -> Result<ChangeSnapshot> {
        Ok(ChangeSnapshot {
            tip: branch.tip,
            bases: branch.bases(metadata)?.into(),
            title: metadata.title.clone(),
            description: metadata.description.clone(),
            archived: metadata.archived,
            landed: metadata.landed.as_ref().map(|landed| landed.commit),
            permanent: metadata.permanent,
            reviewing: metadata.reviewing,
            owners: metadata.owners.clone(),
            endorsers: metadata.endorsers.clone(),
            parents: metadata.parents.clone(),
            review: metadata.review.clone(),
            workspace: branch.workspace()?,
        })
    }

    /// `None` when `one` and `two` share no history.
    pub fn merge_base(&self, one: RevisionId, two: RevisionId) -> Result<Option<RevisionId>> {
        // TODO(joel): use `merge_base_with_graph`
        Ok(self.repo.merge_base(one, two)?.map(|id| RevisionId(id.detach())))
    }

    pub fn is_predecessor(&self, predecessor: RevisionId, successor: RevisionId) -> Result<bool> {
        Ok(self.merge_base(predecessor, successor)? == Some(predecessor))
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

/// `identity` as git records the author of a commit, named by the identity itself since nothing
/// else is known of them.
pub(crate) fn signature(identity: &Identity, time: gix::date::Time) -> gix::actor::Signature {
    gix::actor::Signature { name: identity.as_ref().into(), email: identity.as_ref().into(), time }
}
