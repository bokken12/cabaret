//! What Cabaret knows about a change beyond where its branch points.

use std::collections::{BTreeMap, BTreeSet};

use cabaret_types::{
    ChangeId, ChangeIdRef, Identity, RepoPath, Result, Reviewing, RevisionId,
    log::{LogAction, render},
};
use gix::{ObjectId, refs::transaction::RefEdit};
use nonempty_collections::NEBTreeSet;

use crate::{log, transaction::Transaction};

/// A land of a change, as the land itself recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landed {
    /// The change's tip then.
    pub revision: RevisionId,
    /// What that tip was then measured against, see [`Branch::bases`](crate::branch::Branch::bases).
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

/// What one reviewer has marked reviewed of a change.
#[derive(Clone, Copy, Debug)]
pub struct Reviewed<'a> {
    /// The tip they last reviewed every file at.
    pub whole: Option<RevisionId>,
    /// The tip they marked each file reviewed at since.
    pub files: &'a BTreeMap<RepoPath, RevisionId>,
}

/// What a change's forge change says of it: what its forge events alone fold to, in the forge's
/// own order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForgeChange {
    pub title: Option<String>,
    pub description: Option<String>,
    pub parents: BTreeSet<ChangeId>,
}

/// A change's metadata as of one instant: everything about it except where its branch points.
#[derive(Clone, Debug)]
pub struct Metadata<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    commit: Option<ObjectId>,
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

impl<'txn> Metadata<'txn> {
    /// Whether the change lands into nothing, as a trunk does.
    pub fn is_root(&self) -> bool { self.parents.is_empty() }

    /// The land the change is archived by, given the `tip` of its branch: its latest, while it
    /// stays archived where that landed it. One reopened or committed to since is a change like
    /// any other again.
    pub fn landed_at(&self, tip: RevisionId) -> Option<&Landed> {
        self.landed.as_ref().filter(|landed| self.archived && landed.revision == tip)
    }

    /// Empty metadata, as read from `commit` before anything in it is applied.
    pub fn new(txn: &'txn Transaction<'txn>, id: ChangeId, commit: Option<ObjectId>) -> Self {
        Self {
            txn,
            id,
            commit,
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

    /// The commit this state was read from; `None` before the change's first write.
    pub fn commit(&self) -> Option<ObjectId> { self.commit }

    /// What `reviewer` has marked reviewed; nothing for one who never marked any.
    pub fn reviewed(&self, reviewer: &Identity) -> Reviewed<'_> {
        static NONE: BTreeMap<RepoPath, RevisionId> = BTreeMap::new();
        Reviewed {
            whole: self.reviewed_whole.get(reviewer).copied(),
            files: self.review.get(reviewer).unwrap_or(&NONE),
        }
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
            let candidate = self.txn.metadata(&candidate_id)?;
            if candidate.archived {
                frontier.extend(candidate.parents.iter().cloned());
            } else {
                candidates.insert(candidate_id);
            }
        }
        self.txn.maximal_changes(&candidates)
    }

    /// Fold `id`'s log and read its description, which is the head's file whatever a forge event
    /// set it to along the way.
    pub fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Self> {
        let head = log::head(&txn.repo, id)?;
        let mut metadata = Metadata::new(txn, id.to_owned(), head);
        let Some(head) = head else { return Ok(metadata) };
        for action in log::folded(&txn.repo, head)?.iter().flat_map(|commit| &commit.actions) {
            metadata.apply(action);
        }
        metadata.description = Some(log::description(&txn.repo, head)?).filter(|text| !text.is_empty());
        Ok(metadata)
    }

    /// This change as the land that `commit` made left it: what its log folds to up to that
    /// land, so with whatever was written without seeing the land yet folds before it. It reads
    /// as archived even where the land left it open, so that it stays measured against what the
    /// land recorded; see [`Self::landed_at`]. Its description is the file as the latest of
    /// Cabaret's own writes folded by then had it, forge events holding none.
    pub fn at_land(&self, commit: RevisionId) -> Result<Self> {
        let txn = self.txn;
        let mut metadata = Metadata::new(txn, self.id.clone(), self.commit);
        for log_commit in self.commit.map(|head| log::folded(&txn.repo, head)).transpose()?.into_iter().flatten() {
            if let (None, Some(description)) = (&log_commit.forge_event, log_commit.description) {
                let text = String::from_utf8(txn.repo.find_blob(description)?.take_data())?;
                metadata.description = Some(text).filter(|text| !text.is_empty());
            }
            for action in &log_commit.actions {
                metadata.apply(action);
                if matches!(action, LogAction::Land { commit: landed, .. } if *landed == commit) {
                    metadata.archived = true;
                    return Ok(metadata);
                }
            }
        }
        Err(format!("{} never landed as {commit}", self.id))?
    }

    /// Whether the log records a land of this change that `commit` made, so that
    /// [`Self::at_land`] can read it.
    pub fn records_land(&self, commit: RevisionId) -> Result<bool> {
        let folded = self.commit.map(|head| log::folded(&self.txn.repo, head)).transpose()?.unwrap_or_default();
        let mut actions = folded.iter().flat_map(|log_commit| &log_commit.actions);
        Ok(actions.any(|action| matches!(action, LogAction::Land { commit: landed, .. } if *landed == commit)))
    }

    /// The change's forge change. `None` when its log holds no forge event, so none is known. Where
    /// this differs from the change itself, a write here has yet to reach the forge.
    pub fn forge(&self) -> Result<Option<ForgeChange>> {
        let Some(head) = self.commit else { return Ok(None) };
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

        let txn = self.txn();
        let text = render(&actions)?;
        let tree = log::write_tree(&txn.repo, &text, self.description.as_deref().unwrap_or(""), None)?;

        let referenced: BTreeSet<RevisionId> = actions.iter().filter_map(LogAction::revision).collect();
        let parents = self.commit.map(RevisionId).into_iter().chain(referenced).collect();
        let mut message = text;
        if described {
            message.push_str("edit description\n");
        }
        let commit = txn.commit(tree, parents, message)?;
        Ok(Some(log::edit(&self.id, self.commit, commit.0, "cabaret: metadata")))
    }
}
