//! A change's branch: the one ref of a change that a workspace can hold.

use std::collections::BTreeSet;

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangedFile, Error, FileDiff, Land, Lands, Pathspec, RepoPath, Result, RevisionId,
    SharedConfig, TreeId,
};
use gix::{
    bstr::ByteSlice,
    merge::{
        blob::builtin_driver::text::{Conflict, Labels},
        tree::TreatAsUnresolved,
    },
};
use nonempty_collections::{NEBTreeSet, NEVec, NonEmptyIterator as _};

use crate::{
    metadata::{Metadata, Reviewed},
    transaction::Transaction,
    tree,
};

/// Where the root keeps what every device is to agree on.
const CONFIG_FILE: &str = ".cabaret/config.toml";
/// How many lands a root tells of, whose whole history would otherwise be walked for them.
const ROOT_LANDS: usize = 50;

#[derive(Clone, Debug)]
pub struct Branch<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    /// The revision the branch points at.
    pub tip: RevisionId,
}

impl<'txn> Branch<'txn> {
    pub fn new(txn: &'txn Transaction<'txn>, id: ChangeId, tip: RevisionId) -> Self { Self { txn, id, tip } }

    pub fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Self> {
        let tip = RevisionId(txn.repo.find_reference(&id.branch_ref())?.peel_to_commit()?.id);
        Ok(Self::new(txn, id.to_owned(), tip))
    }

    pub fn txn(&self) -> &'txn Transaction<'txn> { self.txn }

    pub fn id(&self) -> &ChangeIdRef { &self.id }

    /// The revisions this branch is measured against, given its change's `metadata`: the merge
    /// base with each of its parents, keeping only the maximal ones. A root is its own base, so
    /// presents no diff. So would a landed change, its parent holding all of it, so it stays
    /// measured against what its land recorded.
    pub fn bases(&self, metadata: &Metadata<'_>) -> Result<NEBTreeSet<RevisionId>> {
        self.txn.maximal_revisions(&self.parent_bases(metadata)?.nonempty_iter().map(|base| base.tip).collect())
    }

    /// The bases each as a branch of the parent it was taken from, in the order merges take
    /// parents, so merging one in labels its side as merging that parent does. A landed change
    /// names its own for itself, as it holds no conflict whose text its base must match.
    fn parent_bases(&self, metadata: &Metadata<'_>) -> Result<NEVec<Branch<'txn>>> {
        assert_eq!(metadata.id(), self.id(), "a branch is measured by its own change's metadata");
        let txn = self.txn;
        if let Some(landed) = metadata.landed_at(self.tip) {
            return Ok(landed.bases.nonempty_iter().map(|&tip| Branch::new(txn, self.id.clone(), tip)).collect());
        }
        let base = |parent: &ChangeId| {
            let tip = txn
                .merge_base(self.tip, txn.branch(parent)?.tip)?
                .ok_or_else(|| Error::from(format!("{} shares no history with {parent}", self.id)))?;
            Ok::<_, Error>(Branch::new(txn, parent.clone(), tip))
        };
        let mut parents = metadata.parents.iter();
        let Some(first) = parents.next() else { return Ok(NEVec::new(self.clone())) };
        let mut bases = NEVec::new(base(first)?);
        for parent in parents {
            bases.push(base(parent)?);
        }
        Ok(bases)
    }

    /// The changes landed in this branch since its bases, as its first parents tell of them: each
    /// land is a commit that `metadata` records as one, or failing that names its change in a
    /// `Change` trailer, as lands from before changes recorded what landed in them do. Either
    /// way that change's log records it as a land of it. One the log does not record is left
    /// out, as there is no reading the change as it left it: those from before logs recorded
    /// lands, and those of a change whose log was never fetched. Each is titled as it landed. A
    /// root has no base to stop at, so tells of its latest [`ROOT_LANDS`] alone.
    pub fn landed(&self, metadata: &Metadata<'_>) -> Result<Lands> {
        let (hidden, limit) = match metadata.is_root() {
            true => (Vec::new(), ROOT_LANDS),
            false => (self.bases(metadata)?.into_iter().map(|base| base.0).collect(), usize::MAX),
        };
        let mut lands = Lands::default();
        for info in self.txn.repo.rev_walk([self.tip.0]).first_parent_only().with_hidden(hidden).all()? {
            let commit = info?.object()?;
            let revision = RevisionId(commit.id);
            let change = match metadata.received.get(&revision) {
                Some(change) => change.clone(),
                None => {
                    let message = commit.decode()?;
                    let named = message.message_trailers().find(|trailer| trailer.token == "Change");
                    // Other tools write trailers too, so one that names no change is not a land.
                    let Some(change) = named.and_then(|trailer| trailer.value.to_str().ok()?.parse::<ChangeId>().ok())
                    else {
                        continue;
                    };
                    change
                }
            };
            let landed = self.txn.metadata(&change)?;
            if !landed.records_land(revision)? {
                continue;
            }
            if lands.latest.len() == limit {
                lands.earlier = true;
                break;
            }
            let title = landed.at_land(revision)?.title.unwrap_or_else(|| change.to_string());
            lands.latest.push(Land { change, commit: revision, title });
        }
        Ok(lands)
    }

    /// The revision this branch's diff is computed against.
    pub fn base(&self, metadata: &Metadata<'_>) -> Result<RevisionId> {
        let bases = self.parent_bases(metadata)?;
        self.merged(bases.first().tip, &bases)
    }

    /// `start` with each of `bases` merged in as this branch merges its parents, so that a
    /// conflict reads as it does in this branch's own merges.
    fn merged(&self, start: RevisionId, bases: &NEVec<Branch<'txn>>) -> Result<RevisionId> {
        let mut merged = Branch::new(self.txn, self.id.clone(), start);
        for base in bases {
            merged.merge_by(base, |tree, parents| virtual_commit(&self.txn.repo, tree, parents))?;
        }
        Ok(merged.tip)
    }

    /// The file-level changes this branch presents against its base, restricted to those
    /// matching `pathspecs` (all when empty).
    pub fn changed_files(&self, metadata: &Metadata<'_>, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.changed_files_from(self.base(metadata)?, pathspecs)
    }

    /// The file-level changes a reviewer has left to read; see [`Self::review_diffs`].
    pub fn review_files(
        &self,
        metadata: &Metadata<'_>,
        review: Reviewed<'_>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<ChangedFile>> {
        Ok(self.review_diffs(metadata, review, pathspecs)?.into_iter().map(|diff| diff.file).collect())
    }

    /// The file-level changes a reviewer has left to read against the bases, given `review`, the
    /// tip they last marked each file reviewed at, a file never marked counting as reviewed where
    /// they last reviewed the whole change, or else at the base: each file as the tip differs from
    /// that revision with the bases merged in as a rebase would, so only what has changed since
    /// remains to read. Files are keyed by where they end up.
    pub fn review_diffs(
        &self,
        metadata: &Metadata<'_>,
        review: Reviewed<'_>,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<FileDiff>> {
        let bases = self.parent_bases(metadata)?;
        let unmarked = review.whole.unwrap_or(self.merged(bases.first().tip, &bases)?);
        let reviewed_at = |path: &RepoPath| review.files.get(path).copied().unwrap_or(unmarked);
        let mut files = Vec::new();
        for reviewed in review.files.values().copied().chain([unmarked]).collect::<BTreeSet<_>>() {
            let before = self.merged(reviewed, &bases)?;
            let mut changed = self.changed_files_from(before, pathspecs)?;
            changed.retain(|file| reviewed_at(file.path()) == reviewed);
            files.extend(changed.into_iter().map(|file| FileDiff::new(file, before, self.tip)));
        }
        files.sort_by(|a, b| a.file.path().cmp(b.file.path()));
        Ok(files)
    }

    /// The repository's config as this branch's tip has it.
    pub fn config(&self) -> Result<SharedConfig> {
        let tip = self.txn.repo.find_commit(self.tip.0)?.tree()?;
        let path: RepoPath = CONFIG_FILE.parse().expect("the config file is a path");
        let Some(text) = tree::text(&tip, &path)? else { return Ok(SharedConfig::default()) };
        Ok(text?.parse::<SharedConfig>().map_err(|error| format!("{CONFIG_FILE}: {error:?}"))?)
    }

    /// The files whose tip holds conflict markers, as a conflicting [`Self::merge`] commits them
    /// until resolved, among those written by the revisions exclusive to this branch: any
    /// conflict older than those came from a parent, and is that parent's to resolve. A root is
    /// never conflicted, since landing refuses conflicts.
    pub fn conflicted_files(&self, parents: &BTreeSet<ChangeId>) -> Result<BTreeSet<RepoPath>> {
        if parents.is_empty() {
            return Ok(BTreeSet::new());
        }
        let txn = self.txn;
        let mut parent_tips = Vec::new();
        for parent in parents {
            parent_tips.push(txn.branch(parent)?.tip.0);
        }
        let mut written = BTreeSet::new();
        for info in txn.repo.rev_walk([self.tip.0]).with_hidden(parent_tips).all()? {
            written.extend(self.written_files(RevisionId(info?.id))?);
        }

        let marker = format!("{} ", "<".repeat(Conflict::DEFAULT_MARKER_SIZE.into()));
        let tip = txn.repo.find_commit(self.tip.0)?.tree()?;
        let mut conflicted = BTreeSet::new();
        for path in written {
            // A deleted file holds nothing.
            let Some(entry) = tip.lookup_entry_by_path(path.as_ref())? else { continue };
            if entry.object()?.data.lines().any(|line| line.starts_with(marker.as_bytes())) {
                conflicted.insert(path);
            }
        }
        Ok(conflicted)
    }

    /// The files `revision` itself writes: those differing from every one of its parents, so a
    /// merge counts only the files it did not take whole from one side, where its conflicts are.
    fn written_files(&self, revision: RevisionId) -> Result<BTreeSet<RepoPath>> {
        let repo = &self.txn.repo;
        let commit = repo.find_commit(revision.0)?;
        let tree = commit.tree()?;
        let changed_since = |from: Option<&gix::Tree<'_>>| -> Result<BTreeSet<RepoPath>> {
            Ok(tree::changed_files(repo, from, &tree, &[])?.into_iter().map(|file| file.path().clone()).collect())
        };
        let mut parents = commit.parent_ids();
        let Some(first) = parents.next() else { return changed_since(None) };
        let mut written = changed_since(Some(&repo.find_commit(first)?.tree()?))?;
        for parent in parents {
            let changed = changed_since(Some(&repo.find_commit(parent)?.tree()?))?;
            written.retain(|path| changed.contains(path));
        }
        Ok(written)
    }

    fn changed_files_from(&self, base: RevisionId, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        let repo = &self.txn.repo;
        let base = repo.find_commit(base.0)?.tree()?;
        let tip = repo.find_commit(self.tip.0)?.tree()?;
        tree::changed_files(repo, Some(&base), &tip, pathspecs)
    }

    // TODO(joel): for users who are not used to stacking workflows, they may find the rebases encouraged by the change
    // DAG to be somewhat arduous or offputting. To avoid this, it might be good if Cabaret defaulted to a more
    // permissive merge driver. Perhaps we could integrate with mergiraf? They don't have a great interface though.
    // TODO(joel): note that one complication here is that unlike regular git, Cabaret encourages intermediate
    // conflicted states to be committed directly. This means that, to avoid bad conflicts, it needs to be the case that
    // conflicts are resolved in the same way across multiple machines, and thus that we should not allow users to vary
    // or set custom merge drivers.

    /// Merge `other` into this branch as part of `operation`, which names the commit: `None`
    /// when it already contains `other`, else the files left conflicted. A branch with nothing
    /// of its own fast-forwards instead.
    pub fn merge(&mut self, other: &Branch<'txn>, operation: &str) -> Result<Option<BTreeSet<RepoPath>>> {
        let (txn, message) = (self.txn, format!("{operation}: merge {} into {}", other.id, self.id));
        self.merge_by(other, |tree, parents| txn.commit(tree, parents, message))
    }

    /// [`Self::merge`], writing a merge commit with `commit`.
    fn merge_by(
        &mut self,
        other: &Branch<'txn>,
        commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
    ) -> Result<Option<BTreeSet<RepoPath>>> {
        let txn = self.txn;
        if txn.is_predecessor(other.tip, self.tip)? {
            return Ok(None);
        }
        if txn.is_predecessor(self.tip, other.tip)? {
            self.tip = other.tip;
            return Ok(Some(BTreeSet::new()));
        }
        Ok(Some(self.merge_commit(other, commit)?))
    }

    /// Land `other` into this branch as a commit of its own with `message`, so that this branch's
    /// first parents list what landed in it, returning the files left conflicted. One it already
    /// contains has nothing to land: retiring it is archiving's job.
    pub fn land(&mut self, other: &Branch<'txn>, message: String) -> Result<BTreeSet<RepoPath>> {
        let txn = self.txn;
        if txn.is_predecessor(other.tip, self.tip)? {
            Err(format!("{} adds nothing to {}; archive it instead", other.id, self.id))?;
        }
        self.merge_commit(other, |tree, parents| txn.commit(tree, parents, message))
    }

    /// Commit the merge of `other` into this branch with `commit`, returning the files left
    /// conflicted.
    fn merge_commit(
        &mut self,
        other: &Branch<'txn>,
        commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
    ) -> Result<BTreeSet<RepoPath>> {
        let txn = self.txn;
        // Labels are forced rather than read from config so the committed conflict text is
        // identical no matter whose clone performs the merge.
        let repo = &txn.repo;
        let labels =
            Labels { ancestor: Some("base".into()), current: Some(self.id.as_bstr()), other: Some(other.id.as_bstr()) };
        let mut merge = repo.merge_commits(self.tip, other.tip, labels, tree::merge_options(repo)?.into())?;
        let tree = TreeId(merge.tree_merge.tree.write()?.detach());
        let conflicts = merge
            .tree_merge
            .conflicts
            .iter()
            .filter(|conflict| conflict.is_unresolved(TreatAsUnresolved::default()))
            .flat_map(|conflict| [&conflict.ours, &conflict.theirs])
            .map(|change| RepoPath::from_bytes(change.location()))
            .collect::<Result<_>>()?;

        self.tip = commit(tree, vec![self.tip, other.tip])?;
        Ok(conflicts)
    }
}

/// A merge commit no branch holds, written from its `tree` and `parents` alone so that the same
/// merge is the same revision whenever and by whoever it is made.
fn virtual_commit(repo: &gix::Repository, tree: TreeId, parents: Vec<RevisionId>) -> Result<RevisionId> {
    let signature = gix::actor::Signature {
        name: "cabaret".into(),
        email: "cabaret".into(),
        time: gix::date::Time { seconds: 0, offset: 0 },
    };
    let commit = gix::objs::Commit {
        tree: tree.0,
        parents: parents.into_iter().map(Into::into).collect(),
        author: signature.clone(),
        committer: signature,
        encoding: None,
        message: "virtual merge\n".into(),
        extra_headers: Vec::new(),
    };
    Ok(RevisionId(repo.write_object(&commit)?.detach()))
}
