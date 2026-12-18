//! A change's branch: the one ref of a change that a workspace can hold.

use std::collections::BTreeSet;

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangedFile, Error, Land, Lands, Pathspec, RepoPath, Result, RevisionId, SharedConfig,
    TreeId,
};
use gix::{
    bstr::ByteSlice,
    merge::{
        blob::builtin_driver::text::{Conflict, Labels},
        tree::TreatAsUnresolved,
    },
};
use nonempty_collections::{NEBTreeSet, NEVec, NonEmptyIterator as _};

use crate::{change::Change, transaction::Transaction, tree};

/// Where the root keeps what every device is to agree on.
const CONFIG_FILE: &str = ".cabaret/config.toml";
/// How many lands a root tells of, whose whole history would otherwise be walked for them.
const ROOT_LANDS: usize = 50;

// DONE(joel): it's a little weird to need the renamed `Branch` here still. When we're e.g. computing the
// parent bases, is the return type intuitively one side of a marge? That feels somehow like a holdover from the old
// types which wasn't fully thought through. Maybe there is need for some representation of the side of a merge
// conflict, but probably it wouldn't have exactly the same shape/uses as `Branch did?`
//
// claude: Agreed, it was `Branch` kept whole. All a merge needs beyond a revision is the name to label its conflicts
// by, so this is now that pair alone, and merging is a function of two of them.
/// A revision under the name a merge labels its conflicts by, which need be neither that change's
/// tip nor any change's name.
#[derive(Clone, Debug)]
pub(crate) struct Labeled {
    label: ChangeId,
    pub(crate) revision: RevisionId,
}

impl<'txn> Change<'txn> {
<<<<<<< definite-tip
    fn side(&self) -> Side<'txn> { Side::new(self.txn, self.id.clone(), self.tip) }
||||||| base
    fn side(&self) -> Result<Side<'txn>> { Ok(Side::new(self.txn, self.id.clone(), self.tip()?)) }
=======
    fn labeled(&self) -> Result<Labeled> { Ok(Labeled { label: self.id.clone(), revision: self.tip()? }) }
>>>>>>> archive-tip

    /// The revisions this change is measured against: the merge base with each of its parents,
    /// keeping only the maximal ones. A root is its own base, so presents no diff. So would a
    /// landed change, its parent holding all of it, so it stays measured against what its land
    /// recorded.
    pub fn bases(&self) -> Result<NEBTreeSet<RevisionId>> {
        self.txn.maximal_revisions(&self.parent_bases()?.nonempty_iter().map(|base| base.revision).collect())
    }

    /// The bases each labeled for the parent it was taken from, in the order merges take parents,
    /// so merging one in labels its conflicts as merging that parent does. A landed change labels
    /// its own for itself, as it holds no conflict whose text its base must match.
    pub(crate) fn parent_bases(&self) -> Result<NEVec<Labeled>> {
        let txn = self.txn;
        if let Some(landed) = self.landed_at() {
            return Ok(landed
                .bases
                .nonempty_iter()
                .map(|&revision| Labeled { label: self.id.clone(), revision })
                .collect());
        }
        let base = |parent: &ChangeId| {
<<<<<<< definite-tip
            let tip = txn
                .merge_base(self.tip, txn.change(parent)?.tip)?
||||||| base
            let tip = txn
                .merge_base(self.tip()?, txn.change(parent)?.tip()?)?
=======
            let revision = txn
                .merge_base(self.tip()?, txn.change(parent)?.tip()?)?
>>>>>>> archive-tip
                .ok_or_else(|| Error::from(format!("{} shares no history with {parent}", self.id)))?;
            Ok::<_, Error>(Labeled { label: parent.clone(), revision })
        };
<<<<<<< definite-tip
        // A parent that is no change has no tip, so what it lands into is measured against
        // until the parents are fixed.
        let parents = txn.existing(&self.parents)?;
        let mut parents = parents.iter();
        let Some(first) = parents.next() else { return Ok(NEVec::new(self.side())) };
||||||| base
        let mut parents = self.parents.iter();
        let Some(first) = parents.next() else { return Ok(NEVec::new(self.side()?)) };
=======
        let mut parents = self.parents.iter();
        let Some(first) = parents.next() else { return Ok(NEVec::new(self.labeled()?)) };
>>>>>>> archive-tip
        let mut bases = NEVec::new(base(first)?);
        for parent in parents {
            bases.push(base(parent)?);
        }
        Ok(bases)
    }

    /// The changes landed in this change since its bases, as its first parents tell of them: each
    /// land is a commit that its log records as one, or failing that names its change in a
    /// `Change` trailer, as lands from before changes recorded what landed in them do. Either
    /// way that change's log records it as a land of it. One the log does not record is left
    /// out, as there is no reading the change as it left it: those from before logs recorded
    /// lands, and those of a change whose log was never fetched. Each is titled as it landed. A
    /// root has no base to stop at, so tells of its latest [`ROOT_LANDS`] alone.
    pub fn lands(&self) -> Result<Lands> {
        let (hidden, limit) = match self.is_root() {
            true => (Vec::new(), ROOT_LANDS),
            false => (self.bases()?.into_iter().map(|base| base.0).collect(), usize::MAX),
        };
        let mut lands = Lands::default();
        for info in self.txn.repo.rev_walk([self.tip.0]).first_parent_only().with_hidden(hidden).all()? {
            let commit = info?.object()?;
            let revision = RevisionId(commit.id);
            let change = match self.received.get(&revision) {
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
            // What is no longer a change cannot be read as it landed.
            let Some(landed) = self.txn.find(&change)? else { continue };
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

    /// The revision this change's diff is computed against.
    pub fn base(&self) -> Result<RevisionId> {
        let bases = self.parent_bases()?;
        self.merged(bases.first().revision, &bases)
    }

    /// `start` with each of `bases` merged in as this change merges its parents, so that a
    /// conflict reads as it does in this change's own merges.
    pub(crate) fn merged(&self, start: RevisionId, bases: &NEVec<Labeled>) -> Result<RevisionId> {
        let txn = self.txn;
        let mut merged = Labeled { label: self.id.clone(), revision: start };
        for base in bases {
            merge_by(txn, &mut merged, base, |tree, parents| virtual_commit(&txn.repo, tree, parents))?;
        }
        Ok(merged.revision)
    }

    /// The file-level changes this change presents against its base, restricted to those
    /// matching `pathspecs` (all when empty).
    pub fn changed_files(&self, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.changed_files_from(self.base()?, pathspecs)
    }

    /// The repository's config as this change's tip has it.
    pub fn config(&self) -> Result<SharedConfig> {
        let tip = self.txn.repo.find_commit(self.tip.0)?.tree()?;
        let path: RepoPath = CONFIG_FILE.parse().expect("the config file is a path");
        let Some(text) = text(&tip, &path)? else { return Ok(SharedConfig::default()) };
        Ok(text?.parse::<SharedConfig>().map_err(|error| format!("{CONFIG_FILE}: {error:?}"))?)
    }

    /// The files whose tip holds conflict markers, as a conflicting [`Self::merge`] commits them
    /// until resolved, among those written by the revisions exclusive to this change: any
    /// conflict older than those came from a parent, and is that parent's to resolve. A root is
    /// never conflicted, since landing refuses conflicts.
    pub fn conflicted_files(&self) -> Result<BTreeSet<RepoPath>> {
        let (txn, tip) = (self.txn, self.tip);
        if self.parents.is_empty() {
            return Ok(BTreeSet::new());
        }
        let mut parent_tips = Vec::new();
        for parent in &txn.existing(&self.parents)? {
            parent_tips.push(txn.change(parent)?.tip.0);
        }
        let mut written = BTreeSet::new();
        for info in txn.repo.rev_walk([tip.0]).with_hidden(parent_tips).all()? {
            written.extend(self.written_files(RevisionId(info?.id))?);
        }

        let marker = format!("{} ", "<".repeat(Conflict::DEFAULT_MARKER_SIZE.into()));
        let tip = txn.repo.find_commit(tip.0)?.tree()?;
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

    pub(crate) fn changed_files_from(&self, base: RevisionId, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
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

    /// Merge `other` into this change as part of `operation`, which names the commit: `None`
    /// when it already contains `other`, else the files left conflicted. A change with nothing
    /// of its own fast-forwards instead.
    pub fn merge(&mut self, other: &Change<'txn>, operation: &str) -> Result<Option<BTreeSet<RepoPath>>> {
        self.merge_at(other.id(), other.tip, operation)
    }

    /// [`Self::merge`] of `tip` under the name `other`, which need be no change's: origin's
    /// branch is merged so.
    pub fn merge_at(
        &mut self,
        other: &ChangeIdRef,
        tip: RevisionId,
        operation: &str,
    ) -> Result<Option<BTreeSet<RepoPath>>> {
        let (txn, message) = (self.txn, format!("{operation}: merge {other} into {}", self.id));
<<<<<<< definite-tip
        let mut merged = self.side();
        let conflicts = merged
            .merge_by(&Side::new(txn, other.to_owned(), tip), |tree, parents| txn.commit(tree, parents, message))?;
||||||| base
        let mut merged = self.side()?;
        let conflicts = merged
            .merge_by(&Side::new(txn, other.to_owned(), tip), |tree, parents| txn.commit(tree, parents, message))?;
=======
        let (mut merged, other) = (self.labeled()?, Labeled { label: other.to_owned(), revision: tip });
        let conflicts = merge_by(txn, &mut merged, &other, |tree, parents| txn.commit(tree, parents, message))?;
>>>>>>> archive-tip
        // One that already contains `other` stays where it is read from.
        if conflicts.is_some() {
            self.set(merged.revision);
        }
        Ok(conflicts)
    }

    /// Land `other` into this change as a commit of its own with `message`, so that this change's
    /// first parents list what landed in it, returning the files left conflicted. One it already
    /// contains has nothing to land: retiring it is archiving's job.
    pub fn land(&mut self, other: &Change<'txn>, message: String) -> Result<BTreeSet<RepoPath>> {
        let txn = self.txn;
<<<<<<< definite-tip
        let (mut landed, other) = (self.side(), other.side());
        if txn.is_predecessor(other.tip, landed.tip)? {
            Err(format!("{} adds nothing to {}; archive it instead", other.id, self.id))?;
||||||| base
        let (mut landed, other) = (self.side()?, other.side()?);
        if txn.is_predecessor(other.tip, landed.tip)? {
            Err(format!("{} adds nothing to {}; archive it instead", other.id, self.id))?;
=======
        let (mut landed, other) = (self.labeled()?, other.labeled()?);
        if txn.is_predecessor(other.revision, landed.revision)? {
            Err(format!("{} adds nothing to {}; archive it instead", other.label, self.id))?;
>>>>>>> archive-tip
        }
        let conflicts = merge_commit(txn, &mut landed, &other, |tree, parents| txn.commit(tree, parents, message))?;
        self.set(landed.revision);
        Ok(conflicts)
    }
}

/// [`Change::merge`] of `other` into `ours`, which moves to the result, writing a merge commit
/// with `commit`.
fn merge_by(
    txn: &Transaction<'_>,
    ours: &mut Labeled,
    other: &Labeled,
    commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
) -> Result<Option<BTreeSet<RepoPath>>> {
    if txn.is_predecessor(other.revision, ours.revision)? {
        return Ok(None);
    }
    if txn.is_predecessor(ours.revision, other.revision)? {
        ours.revision = other.revision;
        return Ok(Some(BTreeSet::new()));
    }
    Ok(Some(merge_commit(txn, ours, other, commit)?))
}

/// Commit the merge of `other` into `ours`, which moves to it, with `commit`, returning the files
/// left conflicted.
fn merge_commit(
    txn: &Transaction<'_>,
    ours: &mut Labeled,
    other: &Labeled,
    commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
) -> Result<BTreeSet<RepoPath>> {
    // Labels are forced rather than read from config so the committed conflict text is
    // identical no matter whose clone performs the merge.
    let repo = &txn.repo;
    let labels = Labels {
        ancestor: Some("base".into()),
        current: Some(ours.label.as_bstr()),
        other: Some(other.label.as_bstr()),
    };
    let mut merge = repo.merge_commits(ours.revision, other.revision, labels, tree::merge_options(repo)?.into())?;
    let tree = TreeId(merge.tree_merge.tree.write()?.detach());
    let conflicts = merge
        .tree_merge
        .conflicts
        .iter()
        .filter(|conflict| conflict.is_unresolved(TreatAsUnresolved::default()))
        .flat_map(|conflict| [&conflict.ours, &conflict.theirs])
        .map(|change| RepoPath::from_bytes(change.location()))
        .collect::<Result<_>>()?;

    ours.revision = commit(tree, vec![ours.revision, other.revision])?;
    Ok(conflicts)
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

/// The text of the file at `path` in `tree`, or why it is not text; `None` when nothing is there.
pub(crate) fn text(tree: &gix::Tree<'_>, path: &RepoPath) -> Result<Option<std::result::Result<String, Error>>> {
    let Some(entry) = tree.lookup_entry_by_path(path.as_ref())? else { return Ok(None) };
    let data = entry.object()?.try_into_blob()?.take_data();
    Ok(Some(String::from_utf8(data).map_err(Error::from)))
}
