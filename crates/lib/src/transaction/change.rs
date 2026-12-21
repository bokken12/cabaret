//! A change: its branch, the one ref of it that a workspace can hold, and what its log says.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, Error, FileDiff, Identity, Land, Lands, Pathspec, RepoPath,
    Result, Reviewing, RevisionId, SharedConfig, TreeId,
    log::{LogAction, render},
    safeguard::Safeguard,
};
use gix::{
    ObjectId,
    bstr::ByteSlice,
    merge::{
        blob::builtin_driver::text::{Conflict, Labels},
        tree::TreatAsUnresolved,
    },
    refs::transaction::RefEdit,
};
use nonempty_collections::{NEBTreeSet, NEVec, NonEmptyIterator as _};

use super::{Transaction, log, tree};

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

/// What a change's forge change says of it: what its forge events alone fold to, in the forge's
/// own order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForgeChange {
    pub title: Option<String>,
    pub description: Option<String>,
    pub parents: BTreeSet<ChangeId>,
}

/// A change as of one instant: where its branch points, and everything its log says of it.
#[derive(Clone, Debug)]
pub struct Change<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    /// The log commit this was read from; `None` before the change's first write.
    log: Option<ObjectId>,
    /// The revision the branch points at.
    pub tip: RevisionId,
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
    /// The latest land of the change, which stays after an unarchiving; see [`Self::landed_at`].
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

/// What another change's reading can turn on, which its log says whether or not it still has a
/// branch: one landed or archived can be gone, and one just fetched is yet to come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub parents: BTreeSet<ChangeId>,
    pub archived: bool,
    pub permanent: bool,
    /// The commit of its latest land.
    pub landed: Option<RevisionId>,
}

impl Standing {
    pub(crate) fn load(txn: &Transaction<'_>, id: &ChangeIdRef) -> Result<Self> {
        let mut standing = Self::default();
        let folded = log::head(&txn.repo, id)?.map(|head| log::folded(&txn.repo, head)).transpose()?;
        for action in folded.iter().flatten().flat_map(|commit| &commit.actions) {
            match action {
                LogAction::AddParent { parent } => {
                    standing.parents.insert(parent.clone());
                }
                LogAction::RemoveParent { parent } => {
                    standing.parents.remove(parent);
                }
                LogAction::SetArchived { archived } => standing.archived = *archived,
                LogAction::SetPermanent { permanent } => standing.permanent = *permanent,
                LogAction::Land { commit, .. } => standing.landed = Some(*commit),
                _ => {}
            }
        }
        Ok(standing)
    }
}

/// A revision under the name a merge labels its conflicts by.
struct LabeledRevision {
    label: ChangeId,
    revision: RevisionId,
}

impl<'txn> Change<'txn> {
    /// A change nothing has been logged about, as read from `log` before anything in it is applied.
    fn new(txn: &'txn Transaction<'txn>, id: ChangeId, tip: RevisionId, log: Option<ObjectId>) -> Self {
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

    /// `id` as committed, which must have a branch.
    pub(crate) fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Self> {
        Self::fold(txn, id, txn.tip(id)?)
    }

    /// `id` as its log has it but with its branch at `tip`, wherever that is. The description is
    /// the head's file whatever a forge event set it to along the way.
    pub(crate) fn fold(txn: &'txn Transaction<'txn>, id: &ChangeIdRef, tip: RevisionId) -> Result<Self> {
        let head = log::head(&txn.repo, id)?;
        let mut change = Self::new(txn, id.to_owned(), tip, head);
        let Some(head) = head else { return Ok(change) };
        for action in log::folded(&txn.repo, head)?.iter().flat_map(|commit| &commit.actions) {
            change.apply(action);
        }
        change.description = Some(log::description(&txn.repo, head)?).filter(|text| !text.is_empty());
        Ok(change)
    }

    /// `id` as the land that `commit` made left it, `None` if its log records no such land: at the
    /// tip that landed, wherever its branch is now if it has one, and as what its log folds to up
    /// to that land, so with whatever was written without seeing the land yet folds before it. It
    /// reads as archived even where the land left it open, so that it stays measured against what
    /// the land recorded; see [`Self::landed_at`]. Its description is the file as the latest of
    /// Cabaret's own writes folded by then had it, forge events holding none.
    pub fn at_land(txn: &'txn Transaction<'txn>, id: &ChangeIdRef, commit: RevisionId) -> Result<Option<Self>> {
        let Some(head) = log::head(&txn.repo, id)? else { return Ok(None) };
        let folded = log::folded(&txn.repo, head)?;
        let is_land = |action: &LogAction| match action {
            LogAction::Land { revision, commit: landed, .. } if *landed == commit => Some(*revision),
            _ => None,
        };
        let Some(tip) = folded.iter().flat_map(|commit| &commit.actions).find_map(is_land) else { return Ok(None) };
        let mut change = Self::new(txn, id.to_owned(), tip, Some(head));
        for log_commit in &folded {
            if let (None, Some(description)) = (&log_commit.forge_event, log_commit.description) {
                let text = String::from_utf8(txn.repo.find_blob(description)?.take_data())?;
                change.description = Some(text).filter(|text| !text.is_empty());
            }
            for action in &log_commit.actions {
                change.apply(action);
                if is_land(action).is_some() {
                    change.archived = true;
                    return Ok(Some(change));
                }
            }
        }
        unreachable!("the land was just found")
    }

    /// This change with its branch at `tip` instead.
    pub fn at(&self, tip: RevisionId) -> Self { Self { tip, ..self.clone() } }

    pub fn id(&self) -> &ChangeIdRef { &self.id }

    pub fn txn(&self) -> &'txn Transaction<'txn> { self.txn }

    /// Whether the change lands into nothing, as a trunk does.
    pub fn is_root(&self) -> bool { self.parents.is_empty() }

    /// The one parent the change lands into.
    pub fn landing_parent(&self) -> Result<&ChangeId> {
        let change_id = &self.id;
        match self.parents.iter().collect::<Vec<_>>().as_slice() {
            [] => Err(format!("{change_id} cannot land while it has no parents"))?,
            [_, _, ..] => Err(format!("{change_id} cannot land while it has multiple parents"))?,
            [parent] => Ok(parent),
        }
    }

    /// The land the change is archived by: its latest, while it stays archived where that landed
    /// it. One reopened or committed to since is a change like any other again.
    pub fn landed_at(&self) -> Option<&Landed> {
        self.landed.as_ref().filter(|landed| self.archived && landed.revision == self.tip)
    }

    /// The change's forge change. `None` when its log holds no forge event, so none is known. Where
    /// this differs from the change itself, a write here has yet to reach the forge.
    pub fn forge(&self) -> Result<Option<ForgeChange>> {
        let Some(head) = self.log else { return Ok(None) };
        let Some(actions) = log::forge_actions(&self.txn.repo, head)? else { return Ok(None) };
        let mut forge = ForgeChange::default();
        for action in actions {
            match action {
                LogAction::AddParent { parent } => {
                    forge.parents.insert(parent);
                }
                LogAction::RemoveParent { parent } => {
                    forge.parents.remove(&parent);
                }
                LogAction::SetDescription { description } => forge.description = description,
                LogAction::SetTitle { title } => forge.title = title,
                _ => {}
            }
        }
        Ok(Some(forge))
    }

    pub fn snapshot(&self) -> Result<ChangeSnapshot> {
        Ok(ChangeSnapshot {
            tip: self.tip,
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

    /// Everyone who has marked anything reviewed.
    pub fn reviewers(&self) -> BTreeSet<&Identity> { self.review.keys().chain(self.reviewed_whole.keys()).collect() }

    /// Whether `who` is to review every file of the change, as its owners are. Whoever wrote it on
    /// its forge is not: nothing there lets them review their own, which opening it endorsed.
    pub fn reviews_every_file(&self, who: &Identity) -> bool {
        self.owners.contains(who) && self.forge_author.as_ref() != Some(who)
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
            let candidate = self.txn.standing(&candidate_id)?;
            if candidate.archived {
                frontier.extend(candidate.parents.iter().cloned());
            } else {
                candidates.insert(candidate_id);
            }
        }
        self.txn.maximal_changes(&candidates)
    }

    /// Parents in need of fixing make for a base and a landing target the change does not mean.
    pub fn check_parents_fixed(&self) -> Result<()> {
        let fixed = self.fixed_parents()?;
        if fixed != self.parents {
            self.txn.check(Safeguard::UnfixedParents { fixed });
        }
        Ok(())
    }

    fn apply(&mut self, action: &LogAction) {
        match action {
            LogAction::AddOwner { owner } => {
                self.owners.insert(owner.clone());
            }
            LogAction::AddParent { parent } => {
                self.parents.insert(parent.clone());
            }
            LogAction::Dequeue { reason } => self.queue = Some(Queue::Dropped { reason: reason.clone() }),
            LogAction::Endorse { endorser } => {
                self.endorsers.insert(endorser.clone());
            }
            LogAction::Enqueue => self.queue = Some(Queue::Queued),
            LogAction::Forget { reviewer, file } => {
                self.review.entry(reviewer.clone()).or_default().remove(file);
            }
            LogAction::Land { revision, bases, commit } => {
                self.landed = Some(Landed { revision: *revision, bases: bases.clone(), commit: *commit });
            }
            LogAction::Mark { reviewer, file, revision } => {
                self.review.entry(reviewer.clone()).or_default().insert(file.clone(), *revision);
            }
            LogAction::MarkAll { reviewer, revision } => {
                self.review.remove(reviewer);
                self.reviewed_whole.insert(reviewer.clone(), *revision);
            }
            LogAction::Receive { change, commit } => {
                self.received.insert(*commit, change.clone());
            }
            LogAction::RemoveOwner { owner } => {
                self.owners.remove(owner);
            }
            LogAction::RemoveParent { parent } => {
                self.parents.remove(parent);
            }
            LogAction::SetArchived { archived } => self.archived = *archived,
            LogAction::SetDescription { description } => self.description.clone_from(description),
            LogAction::SetForgeAuthor { author } => self.forge_author = Some(author.clone()),
            LogAction::SetPermanent { permanent } => self.permanent = *permanent,
            LogAction::SetReviewing { reviewing } => self.reviewing = *reviewing,
            LogAction::SetTitle { title } => self.title.clone_from(title),
            LogAction::Unendorse { endorser } => {
                self.endorsers.remove(endorser);
            }
        }
    }

    /// The actions that take `before` to `self`; empty when nothing changed.
    pub fn actions_since(&self, before: &Self) -> Vec<LogAction> {
        let mut actions = Vec::new();
        for owner in before.owners.difference(&self.owners) {
            actions.push(LogAction::RemoveOwner { owner: owner.clone() });
        }
        for owner in self.owners.difference(&before.owners) {
            actions.push(LogAction::AddOwner { owner: owner.clone() });
        }
        for endorser in before.endorsers.difference(&self.endorsers) {
            actions.push(LogAction::Unendorse { endorser: endorser.clone() });
        }
        for endorser in self.endorsers.difference(&before.endorsers) {
            actions.push(LogAction::Endorse { endorser: endorser.clone() });
        }
        for parent in before.parents.difference(&self.parents) {
            actions.push(LogAction::RemoveParent { parent: parent.clone() });
        }
        for parent in self.parents.difference(&before.parents) {
            actions.push(LogAction::AddParent { parent: parent.clone() });
        }
        if self.landed != before.landed {
            let Landed { revision, bases, commit } = self.landed.clone().expect("a land is never taken back");
            actions.push(LogAction::Land { revision, bases, commit });
        }
        assert!(before.received.iter().all(|land| self.received.get_key_value(land.0) == Some(land)));
        for (commit, change) in self.received.iter().filter(|(commit, _)| !before.received.contains_key(commit)) {
            actions.push(LogAction::Receive { change: change.clone(), commit: *commit });
        }
        if self.archived != before.archived {
            actions.push(LogAction::SetArchived { archived: self.archived });
        }
        if self.permanent != before.permanent {
            actions.push(LogAction::SetPermanent { permanent: self.permanent });
        }
        if self.reviewing != before.reviewing {
            actions.push(LogAction::SetReviewing { reviewing: self.reviewing });
        }
        if self.title != before.title {
            actions.push(LogAction::SetTitle { title: self.title.clone() });
        }
        assert!(
            self.reviewed_whole == before.reviewed_whole && self.forge_author == before.forge_author,
            "only a forge event says who reviewed a whole change, or who opened its forge change"
        );
        for (reviewer, files) in &before.review {
            let kept = |file: &RepoPath| self.review.get(reviewer).is_some_and(|files| files.contains_key(file));
            assert!(files.keys().all(kept), "review is never taken back");
        }
        for (reviewer, files) in &self.review {
            let previous = |file: &RepoPath| before.review.get(reviewer).and_then(|files| files.get(file));
            for (file, revision) in files.iter().filter(|(file, revision)| previous(file) != Some(revision)) {
                actions.push(LogAction::Mark { reviewer: reviewer.clone(), file: file.clone(), revision: *revision });
            }
        }
        actions
    }

    /// Write how this differs from `before` as a commit on the one this was read from: the actions
    /// (see [`Self::actions_since`]), and the description as it now is. Returns the ref edit that
    /// publishes it, or `None` when nothing changed. The edit expects the commit this was read
    /// from, so a concurrent write fails rather than being overwritten.
    pub fn write_since(&self, before: &Self) -> Result<Option<RefEdit>> {
        let actions = self.actions_since(before);
        let described = self.description != before.description;
        if actions.is_empty() && !described {
            return Ok(None);
        }

        let txn = self.txn;
        let text = render(&actions)?;
        let tree = log::write_tree(&txn.repo, &text, self.description.as_deref().unwrap_or(""), None)?;

        let referenced: BTreeSet<RevisionId> = actions.iter().filter_map(LogAction::revision).collect();
        let parents = self.log.map(RevisionId).into_iter().chain(referenced).collect();
        let mut message = text;
        if described {
            message.push_str("edit description\n");
        }
        let commit = txn.commit(tree, parents, message)?;
        Ok(Some(log::edit(&self.id, self.log, commit.0, "cabaret: metadata")))
    }

    /// This change's tip, which merges label by its name.
    fn labeled(&self) -> LabeledRevision { LabeledRevision { label: self.id.clone(), revision: self.tip } }

    /// The revisions the change is measured against: the merge base with each of its parents,
    /// keeping only the maximal ones. A root is its own base, so presents no diff. So would a
    /// landed change, its parent holding all of it, so it stays measured against what its land
    /// recorded.
    pub fn bases(&self) -> Result<NEBTreeSet<RevisionId>> {
        self.txn.maximal_revisions(&self.parent_bases()?.nonempty_iter().map(|base| base.revision).collect())
    }

    /// The bases each labeled for the parent it was taken from, in the order merges take parents,
    /// so merging one in labels its side as merging that parent does. A landed change labels its
    /// own for itself, as it holds no conflict whose text its base must match.
    fn parent_bases(&self) -> Result<NEVec<LabeledRevision>> {
        let txn = self.txn;
        if let Some(landed) = self.landed_at() {
            return Ok(landed
                .bases
                .nonempty_iter()
                .map(|&revision| LabeledRevision { label: self.id.clone(), revision })
                .collect());
        }
        let base = |parent: &ChangeId| {
            let revision = txn
                .merge_base(self.tip, txn.tip(parent)?)?
                .ok_or_else(|| Error::from(format!("{} shares no history with {parent}", self.id)))?;
            Ok::<_, Error>(LabeledRevision { label: parent.clone(), revision })
        };
        let mut parents = self.parents.iter();
        let Some(first) = parents.next() else { return Ok(NEVec::new(self.labeled())) };
        let mut bases = NEVec::new(base(first)?);
        for parent in parents {
            bases.push(base(parent)?);
        }
        Ok(bases)
    }

    /// The changes landed in this change since its bases, as its first parents tell of them: each
    /// land is a commit that this one's log records as one, or failing that names its change in a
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
            let Some(landed) = Self::at_land(self.txn, &change, revision)? else { continue };
            if lands.latest.len() == limit {
                lands.earlier = true;
                break;
            }
            let title = landed.title.unwrap_or_else(|| change.to_string());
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
    fn merged(&self, start: RevisionId, bases: &NEVec<LabeledRevision>) -> Result<RevisionId> {
        let mut merged = LabeledRevision { label: self.id.clone(), revision: start };
        for base in bases {
            merge(self.txn, &mut merged, base, |tree, parents| virtual_commit(&self.txn.repo, tree, parents))?;
        }
        Ok(merged.revision)
    }

    /// The file-level changes this change presents against its base, restricted to those
    /// matching `pathspecs` (all when empty).
    pub fn changed_files(&self, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.changed_files_from(self.base()?, pathspecs)
    }

    /// The file-level changes `reviewer` has left to read against the bases, by the
    /// tip they last marked each file reviewed at, a file never marked counting as reviewed where
    /// they last reviewed the whole change, or else at the base: each file as the tip differs from
    /// that revision with the bases merged in as a rebase would, so only what has changed since
    /// remains to read. Files are keyed by where they end up.
    pub fn unread_diffs(&self, reviewer: &Identity, pathspecs: &[Pathspec]) -> Result<Vec<FileDiff>> {
        static NONE: BTreeMap<RepoPath, RevisionId> = BTreeMap::new();
        let marked = self.review.get(reviewer).unwrap_or(&NONE);
        let bases = self.parent_bases()?;
        let unmarked = match self.reviewed_whole.get(reviewer) {
            Some(&whole) => whole,
            None => self.merged(bases.first().revision, &bases)?,
        };
        let reviewed_at = |path: &RepoPath| marked.get(path).copied().unwrap_or(unmarked);
        let mut files = Vec::new();
        for reviewed in marked.values().copied().chain([unmarked]).collect::<BTreeSet<_>>() {
            let before = self.merged(reviewed, &bases)?;
            let mut changed = self.changed_files_from(before, pathspecs)?;
            changed.retain(|file| reviewed_at(file.path()) == reviewed);
            files.extend(changed.into_iter().map(|file| FileDiff::new(file, before, self.tip)));
        }
        files.sort_by(|a, b| a.file.path().cmp(b.file.path()));
        Ok(files)
    }

    /// The files of [`Self::unread_diffs`], all of them.
    pub fn unread(&self, reviewer: &Identity) -> Result<BTreeSet<RepoPath>> {
        Ok(self.unread_diffs(reviewer, &[])?.into_iter().map(|diff| diff.file.path().clone()).collect())
    }

    /// The repository's config as this change's tip has it.
    pub fn config(&self) -> Result<SharedConfig> {
        let tip = self.txn.repo.find_commit(self.tip.0)?.tree()?;
        let path: RepoPath = CONFIG_FILE.parse().expect("the config file is a path");
        let Some(text) = tree::text(&tip, &path)? else { return Ok(SharedConfig::default()) };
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
        let txn = self.txn;
        let mut parent_tips = Vec::new();
        for parent in &self.parents {
            parent_tips.push(txn.tip(parent)?.0);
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
            // Conflicting submodule commits leave no markers: a merge keeps its own side's.
            if entry.mode().is_commit() {
                continue;
            }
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

    /// Merge `other`, which conflicts label `label`, into this change as part of `operation`,
    /// which names the commit: `None` when it already contains `other`, else the files left
    /// conflicted. A change with nothing of its own fast-forwards instead.
    pub fn merge(
        &mut self,
        label: &ChangeIdRef,
        other: RevisionId,
        operation: &str,
    ) -> Result<Option<BTreeSet<RepoPath>>> {
        let (txn, message) = (self.txn, format!("{operation}: merge {label} into {}", self.id));
        let (mut merged, other) = (self.labeled(), LabeledRevision { label: label.to_owned(), revision: other });
        let conflicts = merge(txn, &mut merged, &other, |tree, parents| txn.commit(tree, parents, message))?;
        self.tip = merged.revision;
        Ok(conflicts)
    }

    /// Land `other` into this change as a commit of its own with `message`, so that this change's
    /// first parents list what landed in it, returning the files left conflicted. One it already
    /// contains has nothing to land: retiring it is archiving's job.
    pub fn land(&mut self, other: &Change<'txn>, message: String) -> Result<BTreeSet<RepoPath>> {
        let txn = self.txn;
        if txn.is_predecessor(other.tip, self.tip)? {
            Err(format!("{} adds nothing to {}; archive it instead", other.id, self.id))?;
        }
        let mut landed = self.labeled();
        let commit = |tree, parents| txn.commit(tree, parents, message);
        let conflicts = merge_commit(txn, &mut landed, &other.labeled(), commit)?;
        self.tip = landed.revision;
        Ok(conflicts)
    }
}

/// Merge `theirs` into `ours`, which moves to the result, writing a merge commit with `commit`:
/// `None` when `ours` already contains `theirs`, else the files left conflicted. One with nothing
/// of its own fast-forwards instead.
fn merge(
    txn: &Transaction<'_>,
    ours: &mut LabeledRevision,
    theirs: &LabeledRevision,
    commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
) -> Result<Option<BTreeSet<RepoPath>>> {
    if txn.is_predecessor(theirs.revision, ours.revision)? {
        return Ok(None);
    }
    if txn.is_predecessor(ours.revision, theirs.revision)? {
        ours.revision = theirs.revision;
        return Ok(Some(BTreeSet::new()));
    }
    Ok(Some(merge_commit(txn, ours, theirs, commit)?))
}

/// Commit the merge of `theirs` into `ours`, which moves to it, with `commit`, returning the files
/// left conflicted.
fn merge_commit(
    txn: &Transaction<'_>,
    ours: &mut LabeledRevision,
    theirs: &LabeledRevision,
    commit: impl FnOnce(TreeId, Vec<RevisionId>) -> Result<RevisionId>,
) -> Result<BTreeSet<RepoPath>> {
    // Labels are forced rather than read from config so the committed conflict text is
    // identical no matter whose clone performs the merge.
    let repo = &txn.repo;
    let labels = Labels {
        ancestor: Some("base".into()),
        current: Some(ours.label.as_bstr()),
        other: Some(theirs.label.as_bstr()),
    };
    let mut merge = repo.merge_commits(ours.revision, theirs.revision, labels, tree::merge_options(repo)?.into())?;
    let tree = TreeId(merge.tree_merge.tree.write()?.detach());
    let conflicts = merge
        .tree_merge
        .conflicts
        .iter()
        .filter(|conflict| conflict.is_unresolved(TreatAsUnresolved::default()))
        .flat_map(|conflict| [&conflict.ours, &conflict.theirs])
        .map(|change| RepoPath::from_bytes(change.location()))
        .collect::<Result<_>>()?;

    ours.revision = commit(tree, vec![ours.revision, theirs.revision])?;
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

#[cfg(test)]
mod tests {
    use cabaret_types::Actor;

    use super::{
        super::{ChangeOp, Store},
        *,
    };

    /// A change's standing is folded apart from the change once its branch is gone.
    #[test]
    fn standing_is_the_same_without_the_branch() {
        let dir = tempfile::TempDir::new().unwrap();
        let repo = gix::ThreadSafeRepository::init_opts(
            dir.path(),
            gix::create::Kind::Bare,
            gix::create::Options::default(),
            gix::open::Options::isolated(),
        )
        .unwrap();
        let mut store = Store::from(repo);
        store.actor = Actor::Authenticated(Identity("alice@example.com".into()));
        let tree = store.repo.to_thread_local().write_object(gix::objs::Tree::empty()).unwrap().detach();
        let tip = store.query(|txn| txn.commit(TreeId(tree), Vec::new(), "root")).unwrap();

        let ids @ [main, parent, child] = &["main", "parent", "child"].map(|id| id.parse::<ChangeId>().unwrap());
        store
            .transact(
                &BTreeSet::new(),
                &ids.each_ref().map(|id| ChangeOp::Insert { id, tip }),
                |_txn, [main_change, parent_change, child_change]| {
                    main_change.permanent = true;
                    parent_change.parents.insert(main.clone());
                    child_change.parents.insert(parent.clone());
                    Ok(())
                },
            )
            .unwrap();
        store
            .transact(
                &BTreeSet::new(),
                &[ChangeOp::Update(parent), ChangeOp::Update(child)],
                |_txn, [parent_change, child_change]| {
                    parent_change.archived = true;
                    parent_change.landed = Some(Landed { revision: tip, bases: NEBTreeSet::new(tip), commit: tip });
                    child_change.parents = BTreeSet::from([main.clone()]);
                    Ok(())
                },
            )
            .unwrap();

        for id in ids {
            let standing = || store.query(|txn| txn.standing(id)).unwrap();
            let before = standing();
            assert_ne!(before, Standing::default(), "{id}");
            store.repo.to_thread_local().find_reference(&id.branch_ref()).unwrap().delete().unwrap();
            assert_eq!(standing(), before, "{id}");
        }
    }
}
