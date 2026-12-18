//! A change: what its log folds to, see [`crate::log`], and where its branch points.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, Error, FileDiff, Identity, Land, Lands, Pathspec, RepoPath,
    Result, Reviewing, RevisionId, SharedConfig, TreeId,
};
use gix::{
    ObjectId,
    bstr::ByteSlice,
    merge::{
        blob::builtin_driver::text::{Conflict, Labels},
        tree::TreatAsUnresolved,
    },
};
use nonempty_collections::{NEBTreeSet, NEVec, NonEmptyIterator as _};

use crate::{review::text, transaction::Transaction, tree};

/// Where the root keeps what every device is to agree on.
const CONFIG_FILE: &str = ".cabaret/config.toml";
/// How many lands a root tells of, whose whole history would otherwise be walked for them.
const ROOT_LANDS: usize = 50;

/// A land of a change, as the land itself recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landed {
    /// The change's tip then.
    pub revision: RevisionId,
    /// What that tip was then measured against, see [`Change::bases`].
    pub bases: NEBTreeSet<RevisionId>,
    /// The commit that landed it in its parent.
    pub commit: RevisionId,
}

/// Where a change stands with its forge's merge queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Queue {
    /// In it, to be landed or dropped.
    Queued,
    /// Dropped from it unlanded, with the forge's word for why if it gave one.
    Dropped { reason: Option<String> },
}

/// One side of a merge: a revision under the name its conflicts are labeled by, which need be no
/// change's own tip, nor any change's name.
#[derive(Clone, Debug)]
struct Side {
    id: ChangeId,
    tip: RevisionId,
}

/// A change as of one instant.
#[derive(Clone, Debug)]
pub struct Change<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    /// The log commit this was read from; `None` before the change's first write.
    pub(crate) log: Option<ObjectId>,
    /// Where its branch points; `None` for a change held only as a log, as a clone holds every
    /// change archived before it.
    // TODO(joel): every question of the branch fails on such a change only once asked; a type
    // of its own for a change known to have a branch would say so up front.
    tip: Option<RevisionId>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub archived: bool,
    pub permanent: bool,
    pub reviewing: Reviewing,
    pub owners: BTreeSet<Identity>,
    /// Who has approved the change as a whole. Unlike review, this holds however the change evolves.
    pub endorsers: BTreeSet<Identity>,
    /// What the change lands into. None makes this a root.
    pub parents: BTreeSet<ChangeId>,
    pub review: BTreeMap<Identity, BTreeMap<RepoPath, RevisionId>>,
    /// The tip each reviewer last reviewed every file at, as a forge's approval says; `review`
    /// then holds only what they have marked since.
    pub reviewed_whole: BTreeMap<Identity, RevisionId>,
    /// Who opened the change's forge change, having written it there; `None` for a change with
    /// no forge change, or whose forge change a Cabaret opened for it.
    pub forge_author: Option<Identity>,
    /// The latest land of the change, which stays after an unarchiving; see [`Self::archiving_land`].
    pub landed: Option<Landed>,
    /// Where the change stands with its forge's merge queue since it was last queued there;
    /// `None` for one never queued. A land leaves this as it was, the change then being archived.
    // TODO-someday(joel): a change dropped from the queue reads so until it is queued again,
    // whatever is committed to it meanwhile.
    pub queue: Option<Queue>,
    /// The changes landed in this one, by the commit that landed each: what tells a land in its
    /// history from any other commit there, however that commit is worded.
    pub received: BTreeMap<RevisionId, ChangeId>,
}

impl<'txn> Change<'txn> {
    /// Nothing logged, as read from `log` before anything in it is applied.
    pub(crate) fn new(
        txn: &'txn Transaction<'txn>,
        id: ChangeId,
        log: Option<ObjectId>,
        tip: Option<RevisionId>,
    ) -> Self {
        Self {
            txn,
            id,
            log,
            tip,
            title: None,
            description: None,
            archived: false,
            permanent: false,
            reviewing: Reviewing::None,
            owners: BTreeSet::new(),
            endorsers: BTreeSet::new(),
            parents: BTreeSet::new(),
            review: BTreeMap::new(),
            reviewed_whole: BTreeMap::new(),
            forge_author: None,
            landed: None,
            queue: None,
            received: BTreeMap::new(),
        }
    }

    pub fn txn(&self) -> &'txn Transaction<'txn> { self.txn }

    pub fn id(&self) -> &ChangeIdRef { &self.id }

    /// Whether anything has been logged about the change.
    pub fn logged(&self) -> bool { self.log.is_some() }

    /// The revision the branch points at.
    pub fn tip(&self) -> Result<RevisionId> {
        Ok(self.tip.ok_or_else(|| Error::from(format!("{} has no branch here", self.id)))?)
    }

    /// [`Self::tip`], `None` for a change held only as a log.
    pub fn branch(&self) -> Option<RevisionId> { self.tip }

    /// This change as it would be with its branch at `tip`: nothing writes it.
    pub fn at(&self, tip: RevisionId) -> Self { Self { tip: Some(tip), ..self.clone() } }

    /// Start the branch at `tip`.
    pub fn create(&mut self, tip: RevisionId) -> Result<()> {
        if self.tip.is_some() {
            Err(format!("{} already exists", self.id))?;
        }
        self.tip = Some(tip);
        Ok(())
    }

    pub fn move_to(&mut self, tip: RevisionId) {
        assert!(self.tip.is_some(), "only a branch that exists moves");
        self.tip = Some(tip);
    }

    fn side(&self) -> Result<Side> { Ok(Side { id: self.id.clone(), tip: self.tip()? }) }

    /// Whether the change lands into nothing, as a trunk does.
    pub fn is_root(&self) -> bool { self.parents.is_empty() }

    /// The land the change is archived by: its latest, while it stays archived where that landed
    /// it. One reopened or committed to since is a change like any other again.
    pub fn archiving_land(&self) -> Option<&Landed> {
        self.landed.as_ref().filter(|landed| self.archived && Some(landed.revision) == self.tip)
    }

    /// Owners who have not endorsed the change, since every owner is to approve it before it lands.
    pub fn unendorsed(&self) -> BTreeSet<Identity> { self.owners.difference(&self.endorsers).cloned().collect() }

    /// What fixing the parents leaves: archived ones replaced by their own parents, and those
    /// already an ancestor of another dropped. An archived change's parents are what it landed
    /// into, so stay as they are.
    pub fn fixed_parents(&self) -> Result<BTreeSet<ChangeId>> {
        if self.archived {
            return Ok(self.parents.clone());
        }

        let mut candidates = BTreeSet::new();
        let mut frontier: Vec<_> = self.parents.iter().cloned().collect();
        while let Some(candidate_id) = frontier.pop() {
            let candidate = self.txn.change(&candidate_id)?;
            if candidate.archived {
                frontier.extend(candidate.parents.iter().cloned());
            } else {
                candidates.insert(candidate_id);
            }
        }
        self.txn.maximal_changes(&candidates)
    }

    /// The one parent the change lands into.
    pub fn landing_parent(&self) -> Result<&ChangeId> {
        match self.parents.iter().collect::<Vec<_>>().as_slice() {
            [] => Err(format!("{} cannot land while it has no parents", self.id))?,
            [_, _, ..] => Err(format!("{} cannot land while it has multiple parents", self.id))?,
            [parent] => Ok(parent),
        }
    }

    /// The revisions the change is measured against: the merge base with each of its parents,
    /// keeping only the maximal ones. A root is its own base, so presents no diff. So would a
    /// landed change, its parent holding all of it, so it stays measured against what its land
    /// recorded.
    pub fn bases(&self) -> Result<NEBTreeSet<RevisionId>> {
        self.txn.maximal_revisions(&self.parent_bases()?.nonempty_iter().map(|base| base.tip).collect())
    }

    /// The bases each named for the parent it was taken from, in the order merges take parents,
    /// so merging one in labels its side as merging that parent does. A landed change names its
    /// own for itself, as it holds no conflict whose text its base must match.
    fn parent_bases(&self) -> Result<NEVec<Side>> {
        let (txn, tip) = (self.txn, self.tip()?);
        if let Some(landed) = self.archiving_land() {
            return Ok(landed.bases.nonempty_iter().map(|&tip| Side { id: self.id.clone(), tip }).collect());
        }
        let base = |parent: &ChangeId| {
            let base = txn
                .merge_base(tip, txn.change(parent)?.tip()?)?
                .ok_or_else(|| Error::from(format!("{} shares no history with {parent}", self.id)))?;
            Ok::<_, Error>(Side { id: parent.clone(), tip: base })
        };
        let mut parents = self.parents.iter();
        let Some(first) = parents.next() else { return Ok(NEVec::new(self.side()?)) };
        let mut bases = NEVec::new(base(first)?);
        for parent in parents {
            bases.push(base(parent)?);
        }
        Ok(bases)
    }

    /// The changes landed in this one since its bases, as its first parents tell of them: each
    /// land is a commit that this change records as one, or failing that names its change in a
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
        for info in self.txn.repo.rev_walk([self.tip()?.0]).first_parent_only().with_hidden(hidden).all()? {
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
            let landed = self.txn.change(&change)?;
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

    /// The revision the change's diff is computed against.
    pub fn base(&self) -> Result<RevisionId> { self.rebased(None) }

    /// `start`, by default the first base, with each base merged in as this change merges its
    /// parents, so that a conflict reads as it does in this change's own merges.
    pub(crate) fn rebased(&self, start: Option<RevisionId>) -> Result<RevisionId> {
        let txn = self.txn;
        let bases = self.parent_bases()?;
        let mut merged = Side { id: self.id.clone(), tip: start.unwrap_or(bases.first().tip) };
        for base in &bases {
            if let Some((tip, _)) = merge(txn, &merged, base, |tree, parents| virtual_commit(&txn.repo, tree, parents))?
            {
                merged.tip = tip;
            }
        }
        Ok(merged.tip)
    }

    /// The file-level changes the change presents against its base, restricted to those matching
    /// `pathspecs` (all when empty).
    pub fn changed_files(&self, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.changed_files_from(self.base()?, pathspecs)
    }

    /// [`Self::changed_files`], with the revisions holding both sides of each.
    pub fn diffs(&self, pathspecs: &[Pathspec]) -> Result<Vec<FileDiff>> {
        let (base, tip) = (self.base()?, self.tip()?);
        let files = self.changed_files_from(base, pathspecs)?;
        Ok(files.into_iter().map(|file| FileDiff::new(file, base, tip)).collect())
    }

    /// Those of the parents whose tip the change has yet to take in, none once it is archived.
    pub fn behind(&self) -> Result<BTreeSet<ChangeId>> {
        let mut behind = BTreeSet::new();
        if self.archived {
            return Ok(behind);
        }
        for parent in &self.parents {
            if !self.txn.is_predecessor(self.txn.change(parent)?.tip()?, self.tip()?)? {
                behind.insert(parent.clone());
            }
        }
        Ok(behind)
    }

    /// A land is checked out nowhere, whatever holds its change now; read one with
    /// [`Self::at_land`] and clear `workspace`.
    pub fn snapshot(&self) -> Result<ChangeSnapshot> {
        Ok(ChangeSnapshot {
            tip: self.tip()?,
            bases: self.bases()?.into(),
            title: self.title.clone(),
            description: self.description.clone(),
            archived: self.archived,
            landed: self.landed.as_ref().map(|landed| landed.commit),
            permanent: self.permanent,
            reviewing: self.reviewing,
            owners: self.owners.clone(),
            endorsers: self.endorsers.clone(),
            parents: self.parents.clone(),
            review: self.review.clone(),
            workspace: self.workspace()?,
        })
    }

    /// The repository's config as the tip has it.
    pub fn config(&self) -> Result<SharedConfig> {
        let tip = self.txn.repo.find_commit(self.tip()?.0)?.tree()?;
        let path: RepoPath = CONFIG_FILE.parse().expect("the config file is a path");
        let Some(text) = text(&tip, &path)? else { return Ok(SharedConfig::default()) };
        Ok(text?.parse::<SharedConfig>().map_err(|error| format!("{CONFIG_FILE}: {error:?}"))?)
    }

    /// The files whose tip holds conflict markers, as a conflicting [`Self::merge`] commits them
    /// until resolved, among those written by the revisions exclusive to this change: any
    /// conflict older than those came from a parent, and is that parent's to resolve. A root is
    /// never conflicted, since landing refuses conflicts.
    pub fn conflicted_files(&self) -> Result<BTreeSet<RepoPath>> {
        if self.is_root() {
            return Ok(BTreeSet::new());
        }
        let (txn, tip) = (self.txn, self.tip()?);
        let mut parent_tips = Vec::new();
        for parent in &self.parents {
            parent_tips.push(txn.change(parent)?.tip()?.0);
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
        let tip = repo.find_commit(self.tip()?.0)?.tree()?;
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
        self.merge_at(other.id(), other.tip()?, operation)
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
        let theirs = Side { id: other.to_owned(), tip };
        let merged = merge(txn, &self.side()?, &theirs, |tree, parents| txn.commit(tree, parents, message))?;
        Ok(merged.map(|(tip, conflicts)| {
            self.tip = Some(tip);
            conflicts
        }))
    }

    /// Land `other` into this change as a commit of its own with `message`, so that this change's
    /// first parents list what landed in it, returning the files left conflicted. One it already
    /// contains has nothing to land: retiring it is archiving's job.
    pub fn land(&mut self, other: &Change<'txn>, message: String) -> Result<BTreeSet<RepoPath>> {
        let (txn, ours, theirs) = (self.txn, self.side()?, other.side()?);
        if txn.is_predecessor(theirs.tip, ours.tip)? {
            Err(format!("{} adds nothing to {}; archive it instead", other.id, self.id))?;
        }
        let (tip, conflicts) = merge_commit(txn, &ours, &theirs, |tree, parents| txn.commit(tree, parents, message))?;
        self.tip = Some(tip);
        Ok(conflicts)
    }
}

/// `ours` with `theirs` merged in by a merge commit written with `commit`, and the files left
/// conflicted: `None` when it already contains `theirs`, and `theirs` itself when it has nothing
/// of its own.
fn merge(
    txn: &Transaction<'_>,
    ours: &Side,
    theirs: &Side,
    commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
) -> Result<Option<(RevisionId, BTreeSet<RepoPath>)>> {
    if txn.is_predecessor(theirs.tip, ours.tip)? {
        return Ok(None);
    }
    if txn.is_predecessor(ours.tip, theirs.tip)? {
        return Ok(Some((theirs.tip, BTreeSet::new())));
    }
    Ok(Some(merge_commit(txn, ours, theirs, commit)?))
}

/// The merge of `theirs` into `ours` committed with `commit`, and the files left conflicted.
fn merge_commit(
    txn: &Transaction<'_>,
    ours: &Side,
    theirs: &Side,
    commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
) -> Result<(RevisionId, BTreeSet<RepoPath>)> {
    // Labels are forced rather than read from config so the committed conflict text is
    // identical no matter whose clone performs the merge.
    let repo = &txn.repo;
    let labels =
        Labels { ancestor: Some("base".into()), current: Some(ours.id.as_bstr()), other: Some(theirs.id.as_bstr()) };
    let mut merge = repo.merge_commits(ours.tip, theirs.tip, labels, tree::merge_options(repo)?.into())?;
    let tree = TreeId(merge.tree_merge.tree.write()?.detach());
    let conflicts = merge
        .tree_merge
        .conflicts
        .iter()
        .filter(|conflict| conflict.is_unresolved(TreatAsUnresolved::default()))
        .flat_map(|conflict| [&conflict.ours, &conflict.theirs])
        .map(|change| RepoPath::from_bytes(change.location()))
        .collect::<Result<_>>()?;
    Ok((commit(tree, vec![ours.tip, theirs.tip])?, conflicts))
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
