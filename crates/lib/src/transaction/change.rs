//! A change: its branch, the one ref of it that a workspace can hold, and what its log says.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Deref,
    sync::Mutex,
};

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, ConflictMarker, FileDiff, ForgeChangeId, Identity, Land, Lands,
    Pathspec, RepoPath, Result, Reviewing, RevisionId, SharedConfig, TreeId,
    log::{LogAction, render},
    safeguard::{MAX_TITLE, Safeguard},
};
use gix::{
    ObjectId, Repository,
    bstr::{BString, ByteSlice},
    merge::blob::builtin_driver::text::{Conflict, Labels},
    refs::transaction::RefEdit,
};
use nonempty_collections::{NEBTreeSet, NEVec, NonEmptyIterator as _};

use super::{
    Transaction,
    log::{self, LogCommit},
    merge, tree, write_commit,
};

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
    /// The change it landed into; `None` for a land whose log did not say.
    pub into: Option<ChangeId>,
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
/// own order. Of several from the change's branch, this is the latest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForgeChange {
    /// `None` when no event in the log says.
    pub number: Option<ForgeChangeId>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub parents: BTreeSet<ChangeId>,
    pub state: ForgeState,
}

/// Whether a forge change is still to be merged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ForgeState {
    #[default]
    Open,
    /// Closed without merging, from which a forge can reopen it.
    Closed,
    /// Merged, which is for good: more work on the change takes another forge change.
    Merged,
}

/// A change as of one instant: where its branch points, and everything its log says of it, which
/// it derefs to.
#[derive(Clone, Debug)]
pub struct Change<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    /// The revision the branch points at, or for an archived change where archiving left it.
    pub tip: RevisionId,
    logged: Logged,
    /// The actions taken since this was read, which its transaction writes.
    recorded: Vec<LogAction>,
    /// Whether the description was set since this was read.
    described: bool,
}

/// There is no `DerefMut`: [`Change::record`] is how a change is changed, so that its log says so.
impl Deref for Change<'_> {
    type Target = Logged;

    fn deref(&self) -> &Logged { &self.logged }
}

/// What a change's log says of it, whether or not it still has a branch: one landed or archived
/// can be gone, and one just fetched is yet to come.
#[derive(Clone, Debug, Default)]
pub struct Logged {
    /// The log commit this was read from; `None` before the change's first write.
    head: Option<ObjectId>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub archived: bool,
    /// Where archiving left the change, which is its tip for as long as it stays archived. `None`
    /// for one not archived, or whose archive did not say. One whose branch was since pushed past
    /// this is open without its log having said so.
    pub archive_tip: Option<RevisionId>,
    /// Whether the change was last archived or unarchived by a write here, not by what happened to
    /// a forge change of its branch, which need not be the latest.
    pub archived_here: bool,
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
    /// Every land of the change, latest last, which stay after an unarchiving; see
    /// [`Change::landed_at`].
    pub lands: Vec<Landed>,
    /// Review since a land of the change as that left it, by the commit that landed it.
    pub land_review: BTreeMap<RevisionId, BTreeMap<Identity, BTreeMap<RepoPath, RevisionId>>>,
    /// Where the change stands with its forge's merge queue since it was last queued there;
    /// `None` for one never queued. A land leaves this as it was, the change then being archived.
    // TODO-someday(joel): a change dropped from the queue reads so until it is queued again,
    // whatever is committed to it meanwhile.
    pub queue: Option<Queue>,
    /// The changes landed in this one, by the commit that landed each: what tells a land in its
    /// history from any other commit there, however that commit is worded.
    pub received: BTreeMap<RevisionId, ChangeId>,
}

impl Logged {
    /// What `id`'s log folds to.
    pub(crate) fn load(txn: &Transaction<'_>, id: &ChangeIdRef) -> Result<Self> {
        let Transaction { repo, memos: Memos { logs, .. }, .. } = txn;
        let Some(head) = log::head(repo, id)? else { return Ok(Self::default()) };
        let kept = logs.lock().expect("no holder panics").get(&head).cloned();
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let logged = Self::folded(repo, head)?;
        logs.lock().expect("no holder panics").insert(head, logged.clone());
        Ok(logged)
    }

    /// What the log ending at `head` folds to. The description is the head's file whatever a forge
    /// event set it to along the way.
    fn folded(repo: &Repository, head: ObjectId) -> Result<Self> {
        let mut logged = Self { head: Some(head), ..Self::default() };
        for commit in log::folded(repo, head)? {
            for action in &commit.actions {
                logged.replay(&commit, action);
            }
        }
        logged.description = Some(log::description(repo, head)?).filter(|text| !text.is_empty());
        Ok(logged)
    }

    /// Take in `action` of `commit`. A forge closes whatever it merges, which a permanent change
    /// stays open through.
    fn replay(&mut self, commit: &LogCommit, action: &LogAction) {
        let by_forge = commit.forge_event.is_some();
        if !(by_forge && self.permanent && matches!(action, LogAction::Archive { .. })) {
            self.apply(action);
        }
        if by_forge && matches!(action, LogAction::Archive { .. } | LogAction::Unarchive) {
            self.archived_here = false;
        }
    }

    fn apply(&mut self, action: &LogAction) {
        match action {
            LogAction::AddOwner { owner } => {
                self.owners.insert(owner.clone());
            }
            LogAction::AddParent { parent } => {
                self.parents.insert(parent.clone());
            }
            LogAction::Archive { tip } => {
                self.archived = true;
                self.archived_here = true;
                // Not every closing of a forge change says where it left it.
                self.archive_tip = tip.or(self.archive_tip);
            }
            LogAction::Dequeue { reason } => self.queue = Some(Queue::Dropped { reason: reason.clone() }),
            LogAction::Endorse { endorser } => {
                self.endorsers.insert(endorser.clone());
            }
            LogAction::Enqueue => self.queue = Some(Queue::Queued),
            LogAction::Forget { reviewer, file } => {
                self.review.entry(reviewer.clone()).or_default().remove(file);
            }
            LogAction::Land { revision, bases, commit, into } => {
                // A land made through the forge is written both by whoever asked for it and as its event.
                self.lands.retain(|landed| landed.commit != *commit);
                self.lands.push(Landed {
                    revision: *revision,
                    bases: bases.clone(),
                    commit: *commit,
                    into: into.clone(),
                });
            }
            LogAction::Mark { reviewer, file, revision, land } => {
                let files = match land {
                    Some(land) => self.land_review.entry(*land).or_default().entry(reviewer.clone()).or_default(),
                    None => self.review.entry(reviewer.clone()).or_default(),
                };
                files.insert(file.clone(), *revision);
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
            LogAction::SetDescription { description } => self.description.clone_from(description),
            LogAction::SetForgeAuthor { author } => self.forge_author = Some(author.clone()),
            LogAction::SetPermanent { permanent } => self.permanent = *permanent,
            LogAction::SetReviewing { reviewing } => self.reviewing = *reviewing,
            LogAction::SetTitle { title } => self.title.clone_from(title),
            LogAction::Unarchive => {
                self.archived = false;
                self.archived_here = true;
                self.archive_tip = None;
            }
            LogAction::Unendorse { endorser } => {
                self.endorsers.remove(endorser);
            }
        }
    }

    /// Whether the change has a log at all, wherever it is kept.
    pub fn exists(&self) -> bool { self.head.is_some() }

    /// The latest commit of its log; `None` for a change without one.
    pub(crate) fn head(&self) -> Option<ObjectId> { self.head }

    /// The latest land of the change.
    pub fn landed(&self) -> Option<&Landed> { self.lands.last() }

    /// What has the work of the change, taking it as archived: what it landed into, or its parents
    /// if archived without landing. The parents can have been set since by someone yet to see the land.
    pub(crate) fn archived_into(&self) -> BTreeSet<ChangeId> {
        let landed = self.landed().filter(|landed| self.archive_tip == Some(landed.revision));
        landed
            .and_then(|landed| landed.into.clone())
            .map_or_else(|| self.parents.clone(), |into| BTreeSet::from([into]))
    }

    /// Take the review made since `land` of the change as that left it into `review`, for reading
    /// the change so.
    fn take_land_review(&mut self, land: RevisionId) {
        for (reviewer, review) in self.land_review.get(&land).into_iter().flatten() {
            self.review.entry(reviewer.clone()).or_default().extend(review.clone());
        }
    }
}

/// A revision under the name a merge labels its conflicts by.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LabeledRevision {
    label: ChangeId,
    revision: RevisionId,
}

/// What was worked out of objects, which is the same each time but slow to work out.
// TODO-someday(joel): these only grow; bound them, by the files listed rather than the diffs, if a server's do too far.
#[derive(Default)]
pub struct Memos {
    /// The virtual merges made of one revision with another: a driver is a program run for each file.
    virtual_merges: Mutex<BTreeMap<[LabeledRevision; 2], RevisionId>>,
    /// The files that differ from one tree to another.
    changed_files: Mutex<BTreeMap<[TreeId; 2], Vec<ChangedFile>>>,
    /// The merge bases of two revisions, the lesser first as they are the same either way around.
    pub(super) merge_bases: Mutex<BTreeMap<[RevisionId; 2], BTreeSet<RevisionId>>>,
    /// What the log ending at each commit folds to.
    logs: Mutex<BTreeMap<ObjectId, Logged>>,
    /// The conflict markers a tip holds, by it and its bases.
    conflicts: Mutex<BTreeMap<(RevisionId, BTreeSet<RevisionId>), BTreeSet<ConflictMarker>>>,
}

impl<'txn> Change<'txn> {
    /// `id` as committed, which must have a tip; see [`Transaction::tip`].
    pub(crate) fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Self> {
        Self::fold(txn, id, txn.tip(id)?)
    }

    /// `id` as its log has it but with its branch at `tip`, wherever that is, and so archived only
    /// if that is where archiving left it.
    pub(crate) fn fold(txn: &'txn Transaction<'txn>, id: &ChangeIdRef, tip: RevisionId) -> Result<Self> {
        let mut change = Self::new(txn, id.to_owned(), tip, txn.logged(id)?.clone());
        if let Some(left) = change.logged.archive_tip {
            change.logged.archived = left == tip;
        }
        if let Some(land) = change.landed_at().map(|landed| landed.commit) {
            change.logged.take_land_review(land);
        }
        Ok(change)
    }

    fn new(txn: &'txn Transaction<'txn>, id: ChangeId, tip: RevisionId, logged: Logged) -> Self {
        Self { txn, id, tip, logged, recorded: Vec::new(), described: false }
    }

    /// `id` as the land that `commit` made left it, `None` if its log records no such land: at the
    /// tip that landed, wherever its branch is now if it has one, and as what its log folds to up
    /// to that land, so with whatever was written without seeing the land yet folds before it, and
    /// with the review made of it since. It reads as archived even where the land left it open, so
    /// that it stays measured against what the land recorded; see [`Self::landed_at`]. Its
    /// description is the file as the latest of Cabaret's own writes folded by then had it, forge
    /// events holding none.
    pub fn at_land(txn: &'txn Transaction<'txn>, id: &ChangeIdRef, commit: RevisionId) -> Result<Option<Self>> {
        let Some(head) = log::head(&txn.repo, id)? else { return Ok(None) };
        let folded = log::folded(&txn.repo, head)?;
        let is_land = |action: &LogAction| match action {
            LogAction::Land { revision, commit: landed, .. } if *landed == commit => Some(*revision),
            _ => None,
        };
        let Some(tip) = folded.iter().flat_map(|commit| &commit.actions).find_map(is_land) else { return Ok(None) };
        let mut logged = Logged { head: Some(head), ..Logged::default() };
        let mut landed = false;
        for log_commit in &folded {
            if !landed && let (None, Some(description)) = (&log_commit.forge_event, log_commit.description) {
                let text = String::from_utf8(txn.repo.find_blob(description)?.take_data())?;
                logged.description = Some(text).filter(|text| !text.is_empty());
            }
            for action in &log_commit.actions {
                if !landed || reviews(action, tip, commit) {
                    logged.replay(log_commit, action);
                }
                landed |= is_land(action).is_some();
            }
        }
        assert!(landed, "the land was just found");
        logged.archived = true;
        if let Some(into) = logged.landed().and_then(|landed| landed.into.clone()) {
            logged.parents = BTreeSet::from([into]);
        }
        logged.take_land_review(commit);
        Ok(Some(Self::new(txn, id.to_owned(), tip, logged)))
    }

    /// This change with its branch at `tip` instead.
    pub fn at(&self, tip: RevisionId) -> Self { Self { tip, ..self.clone() } }

    pub fn id(&self) -> &ChangeIdRef { &self.id }

    pub fn txn(&self) -> &'txn Transaction<'txn> { self.txn }

    /// Whether the change lands into nothing, as a trunk does.
    pub fn is_root(&self) -> bool { self.parents.is_empty() }

    pub fn check_open(&self) -> Result<()> {
        if self.archived {
            Err(format!("{} is archived", self.id))?;
        }
        Ok(())
    }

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
        self.landed().filter(|landed| self.archived && landed.revision == self.tip)
    }

    /// The change's forge change. `None` when its log holds no forge event, so none is known. Where
    /// this differs from the change itself, a write here has yet to reach the forge.
    pub fn forge(&self) -> Result<Option<ForgeChange>> {
        let Some(head) = self.head else { return Ok(None) };
        let Some((number, actions)) = log::forge_actions(&self.txn.repo, head)? else { return Ok(None) };
        let mut forge = ForgeChange { number, ..ForgeChange::default() };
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
                LogAction::Land { .. } => forge.state = ForgeState::Merged,
                // The forge closes whatever it merges, too.
                LogAction::Archive { .. } if forge.state == ForgeState::Open => forge.state = ForgeState::Closed,
                LogAction::Unarchive => forge.state = ForgeState::Open,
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
            landed: self.landed().map(|landed| landed.commit),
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

    /// What fixing the parents leaves: archived ones replaced by what has their work, and those
    /// already an ancestor of another dropped, once that other has all that this change took from
    /// them. An archived change lands no more, so keeps its own.
    pub fn fixed_parents(&self) -> Result<BTreeSet<ChangeId>> {
        if self.archived {
            return Ok(self.parents.clone());
        }

        let mut candidates = BTreeSet::new();
        let mut frontier: Vec<_> = self.parents.iter().cloned().collect();
        while let Some(candidate_id) = frontier.pop() {
            let candidate = self.txn.logged(&candidate_id)?;
            if candidate.archived {
                frontier.extend(candidate.archived_into());
            } else {
                candidates.insert(candidate_id);
            }
        }
        let mut fixed = candidates.clone();
        for descendant in &candidates {
            for ancestor in &self.txn.ancestors(descendant)? & &candidates {
                if ancestor != *descendant && self.shares_through(&ancestor, descendant)? {
                    fixed.remove(&ancestor);
                }
            }
        }
        Ok(fixed)
    }

    /// Whether `descendant` has all that this change shares with `ancestor`, which is not so while
    /// it has yet to catch up with a land this change already had the work of.
    fn shares_through(&self, ancestor: &ChangeIdRef, descendant: &ChangeIdRef) -> Result<bool> {
        let (txn, tip) = (self.txn, self.txn.tip(descendant)?);
        for shared in txn.merge_bases(self.tip, txn.tip(ancestor)?)? {
            if !txn.is_predecessor(shared, tip)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Parents in need of fixing make for a base and a landing target the change does not mean.
    pub fn check_parents_fixed(&self) -> Result<()> {
        let fixed = self.fixed_parents()?;
        if fixed != self.parents {
            self.txn.check(Safeguard::UnfixedParents { fixed: self.txn.all_named(&fixed)? });
        }
        Ok(())
    }

    /// Take `action`: the change reads as the action leaves it, and its transaction writes the
    /// action to the log.
    pub fn record(&mut self, action: LogAction) {
        self.logged.apply(&action);
        self.recorded.push(action);
    }

    /// Set the description, which the log holds as a file rather than an action.
    pub fn describe(&mut self, description: Option<String>) {
        self.logged.description = description;
        self.described = true;
    }

    /// Set the title to one someone gives, `None` clearing it. One a forge gives is taken as it is.
    pub fn set_title(&mut self, title: Option<String>) -> Result<()> {
        if let Some(title) = &title {
            if title.trim().is_empty() {
                Err("a title cannot be blank")?;
            }
            if title.contains(['\n', '\r']) {
                Err("a title is one line")?;
            }
            let length = title.chars().count();
            if length > MAX_TITLE {
                self.txn.check(Safeguard::LongTitle { length });
            }
        }
        self.record(LogAction::SetTitle { title });
        Ok(())
    }

    /// Set the owners, against safeguards on dropping others than you and on leaving none.
    pub fn set_owners(&mut self, owners: &BTreeSet<Identity>) -> Result<()> {
        if self.owners == *owners {
            return Ok(());
        }
        let mut others = &self.owners - owners;
        others.remove(&self.txn.identity()?);
        if let Some(owners) = NEBTreeSet::try_from_set(others) {
            self.txn.check(Safeguard::RemovesOthers { owners });
        }
        if owners.is_empty() {
            self.txn.check(Safeguard::Ownerless);
        }
        for owner in &self.owners - owners {
            self.record(LogAction::RemoveOwner { owner });
        }
        for owner in owners - &self.owners {
            self.record(LogAction::AddOwner { owner });
        }
        Ok(())
    }

    pub fn set_parents(&mut self, parents: &BTreeSet<ChangeId>) {
        for parent in &self.parents - parents {
            self.record(LogAction::RemoveParent { parent });
        }
        for parent in parents - &self.parents {
            self.record(LogAction::AddParent { parent });
        }
    }

    /// The ref edit that publishes what was recorded, or `None` when nothing was. It expects the
    /// commit this was read from, so a concurrent write fails rather than being overwritten.
    pub(crate) fn write(&self) -> Result<Option<RefEdit>> {
        if self.recorded.is_empty() && !self.described {
            return Ok(None);
        }
        let commit = self.commit_log()?;
        log::edit(&self.txn.repo, &self.id, self.head, commit.0, "cabaret: metadata").map(Some)
    }

    /// Write what was recorded as a commit on the one this was read from, which no ref yet holds:
    /// the actions, and the description as it now is.
    pub(crate) fn commit_log(&self) -> Result<RevisionId> {
        let txn = self.txn;
        let text = render(&self.recorded)?;
        let tree = log::write_tree(&txn.repo, &text, self.description.as_deref().unwrap_or(""), None)?;

        let referenced: BTreeSet<RevisionId> = self.recorded.iter().flat_map(LogAction::revisions).collect();
        let parents = self.head.map(RevisionId).into_iter().chain(referenced).collect();
        let mut message = text;
        if self.described {
            message.push_str("edit description\n");
        }
        txn.commit(tree, parents, message)
    }

    /// This change's tip, which merges label by its name.
    fn labeled(&self) -> LabeledRevision { LabeledRevision { label: self.id.clone(), revision: self.tip } }

    /// The revisions the change is measured against: the merge bases with each of its parents,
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
        let mut bases = Vec::new();
        for parent in &self.parents {
            let shared = txn.merge_bases(self.tip, txn.tip(parent)?)?;
            if shared.is_empty() {
                Err(format!("{} shares no history with {parent}", self.id))?;
            }
            bases.extend(shared.into_iter().map(|revision| LabeledRevision { label: parent.clone(), revision }));
        }
        Ok(NEVec::try_from_vec(bases).unwrap_or_else(|| NEVec::new(self.labeled())))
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
            let title = landed.title.clone().unwrap_or_else(|| change.to_string());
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
        let Transaction { repo, memos: Memos { virtual_merges, .. }, .. } = self.txn;
        let mut merged = LabeledRevision { label: self.id.clone(), revision: start };
        for base in bases {
            let key = [merged.clone(), base.clone()];
            let kept = virtual_merges.lock().expect("no holder panics").get(&key).copied();
            // No ref holds one, so git may since have pruned it.
            if let Some(kept) = kept.filter(|kept| repo.has_object(kept.0)) {
                merged.revision = kept;
                continue;
            }
            merge(self.txn, &mut merged, base, |tree, parents| virtual_commit(repo, tree, parents))?;
            virtual_merges.lock().expect("no holder panics").insert(key, merged.revision);
        }
        Ok(merged.revision)
    }

    /// The file-level changes this change presents against its base, restricted to those
    /// matching `pathspecs` (all when empty).
    pub fn changed_files(&self, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.changed_files_between(self.base()?, self.tip, pathspecs)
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
            let mut changed = self.changed_files_between(before, self.tip, pathspecs)?;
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

    /// How many owners the change is to have: as many as its own config asks for, or a parent's if
    /// more, as what it lands into has a say that it cannot edit away.
    pub fn minimum_owners(&self) -> Result<usize> {
        let mut minimum = self.config()?.minimum_owners;
        for parent in &self.parents {
            minimum = minimum.max(self.txn.change(parent)?.config()?.minimum_owners);
        }
        Ok(minimum.get())
    }

    /// The conflict markers its tip holds, as a conflicting [`Self::merge`] commits them until
    /// resolved, among the files that differ from every one of its bases: a conflict in a file taken
    /// whole from a parent is that parent's to resolve. A root is never conflicted, since landing
    /// refuses conflicts.
    pub fn conflicts(&self) -> Result<BTreeSet<ConflictMarker>> {
        if self.is_root() {
            return Ok(BTreeSet::new());
        }
        let bases: BTreeSet<RevisionId> = self.bases()?.into();
        let Transaction { repo, memos: Memos { conflicts, .. }, .. } = self.txn;
        let key = (self.tip, bases.clone());
        let kept = conflicts.lock().expect("no holder panics").get(&key).cloned();
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let mut written: Option<BTreeSet<RepoPath>> = None;
        for base in bases {
            let changed = self.changed_files_between(base, self.tip, &[])?.into_iter().map(|file| file.path().clone());
            written = Some(match written {
                Some(written) => changed.filter(|path| written.contains(path)).collect(),
                None => changed.collect(),
            });
        }

        let tip = repo.find_commit(self.tip.0)?.tree()?;
        let mut found = BTreeSet::new();
        for path in written.expect("a change has a base") {
            // A deleted file holds nothing.
            let Some(entry) = tree::entry(&tip, path.as_bstr())? else { continue };
            // Conflicting submodule commits leave no markers: a merge keeps its own side's.
            if entry.mode().is_commit() {
                continue;
            }
            let object = entry.object()?;
            let opening = (1..).zip(object.data.lines()).filter(|(_, line)| opens_conflict(line));
            found.extend(opening.map(|(line, _)| ConflictMarker { path: path.clone(), line }));
        }
        conflicts.lock().expect("no holder panics").insert(key, found.clone());
        Ok(found)
    }

    /// The files [`Self::conflicts`] are in.
    pub fn conflicted_files(&self) -> Result<BTreeSet<RepoPath>> {
        Ok(self.conflicts()?.into_iter().map(|conflict| conflict.path).collect())
    }

    /// The files `workspace`, which holds this change, has saved that differ from the change's base,
    /// with the revisions holding both sides of each: the after side is a commit no branch holds.
    pub fn saved_diffs(&self, workspace: &super::Workspace<'_>) -> Result<Vec<FileDiff>> {
        let base = self.base()?;
        let saved = virtual_commit(&self.txn.repo, workspace.saved_tree(&[])?, vec![self.tip])?;
        let files = self.changed_files_between(base, saved, &[])?;
        Ok(files.into_iter().map(|file| FileDiff::new(file, base, saved)).collect())
    }

    pub(super) fn changed_files_between(
        &self,
        base: RevisionId,
        tip: RevisionId,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<ChangedFile>> {
        let Transaction { repo, memos: Memos { changed_files, .. }, .. } = self.txn;
        let base = repo.find_commit(base.0)?.tree()?;
        let tip = repo.find_commit(tip.0)?.tree()?;
        let key = [TreeId(base.id), TreeId(tip.id)];
        let kept = changed_files.lock().expect("no holder panics").get(&key).cloned();
        let files = match kept {
            Some(files) => files,
            None => {
                let files = tree::changed_files(repo, Some(&base), &tip)?;
                changed_files.lock().expect("no holder panics").insert(key, files.clone());
                files
            }
        };
        tree::matching(repo, files, pathspecs)
    }

    // TODO-someday(joel): offer resolving the conflicts this leaves with a tool such as mergiraf, as `jj resolve
    // --tool` does. Given both sides and their base it does better than `mergiraf solve` can from the markers.

    /// Merge `other`, which conflicts label `label`, into this change as part of `operation`,
    /// which names the commit: `None` when it already contains `other`, else the files left
    /// conflicted. A change with nothing of its own fast-forwards instead.
    ///
    /// The commit is an [`automatic_commit`] as late as the later side, so that the same merge made
    /// twice is one commit. Were it two, work on top of each would merge from a base made up from
    /// their parents, whose conflicts match neither side's. Its message goes by ids, as titles change.
    pub fn merge(
        &mut self,
        label: &ChangeIdRef,
        other: RevisionId,
        operation: &str,
    ) -> Result<Option<BTreeSet<RepoPath>>> {
        let (txn, message) = (self.txn, format!("{operation}: merge {label} into {}", self.id));
        let (mut merged, other) = (self.labeled(), LabeledRevision { label: label.to_owned(), revision: other });
        let time = |revision: RevisionId| -> Result<_> { Ok(txn.repo.find_commit(revision.0)?.time()?.seconds) };
        let seconds = time(self.tip)?.max(time(other.revision)?);
        let conflicts = merge(txn, &mut merged, &other, |tree, parents| {
            automatic_commit(&txn.repo, tree, parents, seconds, message)
        })?;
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

    /// Commit the undoing of what `reverted` brings over its base, returning the files left
    /// conflicted: a merge of this change with that base, as though both were made from its tip.
    pub fn revert(&mut self, reverted: &Change<'_>) -> Result<BTreeSet<RepoPath>> {
        let txn = self.txn;
        let before = format!("before {}", reverted.id);
        let labels = Labels {
            ancestor: Some(reverted.id.as_bstr()),
            current: Some(self.id.as_bstr()),
            other: Some(before.as_str().into()),
        };
        let ours = txn.repo.find_commit(self.tip.0)?.tree()?;
        let theirs = txn.repo.find_commit(reverted.base()?.0)?.tree()?;
        let base = txn.repo.find_commit(reverted.tip.0)?.tree_id()?.detach();
        let merged = merge::trees(&txn.repo, base, &ours, &theirs, labels)?;
        if merged.tree == ours.id {
            Err(format!("the parents hold nothing {} brought to revert", reverted.id))?;
        }
        let message = self.title.clone().unwrap_or_else(|| self.id.to_string());
        self.tip = txn.commit(TreeId(merged.tree), vec![self.tip], message)?;
        Ok(merged.conflicts)
    }
}

/// Whether `action`, folded after the land of `tip` as `commit`, is review of what landed: it names
/// the land, or is of that very tip, as by someone who had yet to see it land.
fn reviews(action: &LogAction, tip: RevisionId, commit: RevisionId) -> bool {
    match action {
        LogAction::Mark { land: Some(land), .. } => *land == commit,
        LogAction::Mark { revision, land: None, .. } | LogAction::MarkAll { revision, .. } => *revision == tip,
        _ => false,
    }
}

/// Whether `line` is the marker opening a conflict, which attributes or a conflict within another
/// may have made longer than the default.
fn opens_conflict(line: &[u8]) -> bool {
    let size = line.iter().take_while(|&&byte| byte == b'<').count();
    size >= Conflict::DEFAULT_MARKER_SIZE.into() && line.get(size) == Some(&b' ')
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
    let labels = Labels {
        ancestor: Some("base".into()),
        current: Some(ours.label.as_bstr()),
        other: Some(theirs.label.as_bstr()),
    };
    let merged = merge::commits(&txn.repo, ours.revision, theirs.revision, labels)?;
    ours.revision = commit(TreeId(merged.tree), vec![ours.revision, theirs.revision])?;
    Ok(merged.conflicts)
}

/// A commit no branch holds, whose every byte is the same whichever device writes it.
fn virtual_commit(repo: &gix::Repository, tree: TreeId, parents: Vec<RevisionId>) -> Result<RevisionId> {
    automatic_commit(repo, tree, parents, 0, "virtual merge\n")
}

/// A commit by Cabaret itself, written from the arguments alone so that the same merge is the same
/// revision whenever and by whoever it is made.
fn automatic_commit(
    repo: &gix::Repository,
    tree: TreeId,
    parents: Vec<RevisionId>,
    seconds: gix::date::SecondsSinceUnixEpoch,
    message: impl Into<BString>,
) -> Result<RevisionId> {
    let signature = gix::actor::Signature {
        name: "cabaret".into(),
        email: "cabaret".into(),
        time: gix::date::Time { seconds, offset: 0 },
    };
    write_commit(repo, signature, tree, parents, message)
}
