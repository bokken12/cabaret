//! A change, and what Cabaret knows about it beyond where its branch points. Stored behind a ref
//! as a graph of commits each holding one write's actions, see [`cabaret_types::log`], beside the
//! description as a file of its own so git merges edits to it; both are facts about storage
//! rather than about the change.

use std::collections::{BTreeMap, BTreeSet, btree_map};

use cabaret_types::{
    ChangeId, ChangeIdRef, ForgeEventId, Identity, RepoPath, Result, Reviewing, RevisionId, TimestampS, TreeId,
    log::{self, ForgeEvent, Format, LogAction},
};
use gix::{
    ObjectId, Repository, Tree,
    diff::blob::InternedInput,
    merge::blob::builtin_driver::{
        self,
        text::{Labels, Options},
    },
    objs::tree::{Entry, EntryKind},
    refs::{
        FullName, Target,
        transaction::{Change as RefChange, LogChange, PreviousValue, RefEdit, RefLog},
    },
};
use nonempty_collections::NEBTreeSet;

use crate::{
    transaction::{Transaction, signature},
    tree::diff3,
};

const ACTIONS_FILE: &str = "actions.jsonl";
/// Always present, empty for no description, so clearing it on one device while editing it on
/// another merges as a text conflict rather than a modify/delete one.
const DESCRIPTION_FILE: &str = "description.md";
/// Present only in a commit imported from a forge, holding the id of the event it records.
const FORGE_EVENT_FILE: &str = "forge-event";
/// Names the format the commit is written in, see [`Format::named`].
const FORMAT_FILE: &str = "format";

/// The text of `name` in `tree`, or `None` when no file is there.
fn file(tree: &Tree<'_>, name: &str) -> Result<Option<String>> {
    let Some(entry) = tree.find_entry(name) else { return Ok(None) };
    let mut blob = entry.object()?.try_into_blob()?;
    Ok(Some(String::from_utf8(blob.take_data())?))
}

/// One commit of a log: the actions it took, and the log commits it was written on.
struct LogCommit {
    time: TimestampS,
    parents: Vec<ObjectId>,
    actions: Vec<LogAction>,
    /// The forge event this records. Such a commit has no parents, since nothing of the importing
    /// log goes into it: every device importing the event writes the same commit.
    forge_event: Option<ForgeEventId>,
    /// The blob of its description file.
    description: Option<ObjectId>,
}

impl LogCommit {
    /// Every parent of a log commit is another log commit except the revisions its actions refer
    /// to, see [`LogAction::revision`].
    fn read(repo: &Repository, id: ObjectId) -> Result<Self> {
        let commit = repo.find_commit(id)?;
        let tree = commit.tree()?;
        let named = file(&tree, FORMAT_FILE)?.ok_or_else(|| format!("log commit {id} has no {FORMAT_FILE}"))?;
        let format = Format::named(&named).ok_or_else(|| {
            format!("log commit {id} is written in format {named}, which takes a newer Cabaret than this one to read")
        })?;
        let text = file(&tree, ACTIONS_FILE)?.ok_or_else(|| format!("log commit {id} has no {ACTIONS_FILE}"))?;
        let actions = log::parse(format, &text)?;
        let forge_event = file(&tree, FORGE_EVENT_FILE)?.map(|event| event.parse()).transpose()?;
        let referenced: BTreeSet<ObjectId> =
            actions.iter().filter_map(LogAction::revision).map(ObjectId::from).collect();
        let parents: Vec<ObjectId> = commit.parent_ids().map(gix::Id::detach).collect();
        if let Some(missing) = referenced.iter().find(|revision| !parents.contains(revision)) {
            Err(format!("log commit {id} refers to {missing} without taking it as a parent"))?;
        }
        let parents: Vec<ObjectId> = parents.into_iter().filter(|parent| !referenced.contains(parent)).collect();
        if forge_event.is_some() && !parents.is_empty() {
            Err(format!("log commit {id} records a forge event, so cannot have been written on other commits"))?;
        }
        let description = tree.find_entry(DESCRIPTION_FILE).map(|entry| entry.object_id());
        Ok(Self { time: commit.time()?.seconds, parents, actions, forge_event, description })
    }

    /// Where this folds among the commits whose parents are all folded, ties broken by `id`.
    fn fold_order(&self, id: ObjectId) -> (bool, TimestampS, ObjectId) { (self.forge_event.is_some(), self.time, id) }
}

// TODO-someday(joel): every read folds the whole log. Materialize the state, stored on each log
// commit or cached locally by head, and extend it by replaying only the commits after the latest
// one that every other commit is an ancestor or descendant of, where the fold order agrees.
/// Every commit of the log ending at `head`, by id.
fn commits(repo: &Repository, head: ObjectId) -> Result<BTreeMap<ObjectId, LogCommit>> {
    let mut commits = BTreeMap::new();
    let mut frontier = vec![head];
    while let Some(id) = frontier.pop() {
        if let btree_map::Entry::Vacant(slot) = commits.entry(id) {
            frontier.extend(&slot.insert(LogCommit::read(repo, id)?).parents);
        }
    }
    Ok(commits)
}

/// Every commit of the log ending at `head`, each after all those it was written on. Commits
/// written without seeing each other go in time order, ties broken by id, so that every device
/// folds the same log alike. A forge event goes after every write that did not see it, whatever
/// their clocks say: the forge holds what it reports, so only a write made knowing of the event
/// can mean to change it.
fn folded(repo: &Repository, head: ObjectId) -> Result<Vec<LogCommit>> {
    let mut commits = commits(repo, head)?;

    let mut children: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    for (id, commit) in &commits {
        for parent in &commit.parents {
            children.entry(*parent).or_default().push(*id);
        }
    }
    let mut unfolded_parents: BTreeMap<ObjectId, usize> =
        commits.iter().map(|(id, commit)| (*id, commit.parents.len())).collect();
    let mut ready: BTreeSet<_> = commits
        .iter()
        .filter(|(_, commit)| commit.parents.is_empty())
        .map(|(id, commit)| commit.fold_order(*id))
        .collect();
    let mut folded = Vec::new();
    while let Some((_, _, id)) = ready.pop_first() {
        folded.push(commits.remove(&id).expect("each commit is ready once"));
        for child in children.remove(&id).into_iter().flatten() {
            let unfolded = unfolded_parents.get_mut(&child).expect("every child is a commit of the log");
            *unfolded -= 1;
            if *unfolded == 0 {
                ready.insert(commits[&child].fold_order(child));
            }
        }
    }
    assert!(commits.is_empty(), "every commit of a log is folded");
    Ok(folded)
}

/// A log commit's tree: `actions` in the latest format, the description as it then is, and the
/// forge event it records if any.
fn write_tree(
    repo: &Repository,
    actions: &str,
    description: &str,
    forge_event: Option<&ForgeEventId>,
) -> Result<TreeId> {
    let mut files = vec![
        (ACTIONS_FILE, actions.to_owned()),
        (DESCRIPTION_FILE, description.to_owned()),
        (FORMAT_FILE, log::LATEST.name().to_owned()),
    ];
    files.extend(forge_event.map(|event| (FORGE_EVENT_FILE, event.to_string())));
    let mut entries = Vec::new();
    for (name, text) in files {
        entries.push(Entry {
            mode: EntryKind::Blob.into(),
            filename: name.into(),
            oid: repo.write_blob(text)?.detach(),
        });
    }
    entries.sort();
    Ok(TreeId(repo.write_object(&gix::objs::Tree { entries })?.detach()))
}

/// The log commit recording `event`, written from nothing but the event so that it is the same
/// commit on every device.
fn forge_commit(repo: &Repository, event: &ForgeEvent) -> Result<ObjectId> {
    let text = log::render(&event.actions)?;
    let signature = signature(&event.author, gix::date::Time { seconds: event.time, offset: 0 });
    let commit = gix::objs::Commit {
        tree: write_tree(repo, &text, "", Some(&event.id))?.0,
        // A merge's land and archive may refer to the one revision.
        parents: event
            .actions
            .iter()
            .filter_map(LogAction::revision)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(ObjectId::from)
            .collect(),
        author: signature.clone(),
        committer: signature,
        encoding: None,
        message: text.into(),
        extra_headers: Vec::new(),
    };
    Ok(repo.write_object(&commit)?.detach())
}

/// Where the branch `name` points, `None` when there is no such branch.
fn branch(repo: &Repository, name: &FullName) -> Result<Option<RevisionId>> {
    Ok(match repo.try_find_reference(name)? {
        Some(mut branch) => Some(RevisionId(branch.peel_to_commit()?.id)),
        None => None,
    })
}

/// The description as the log commit `id` has it, empty for none.
fn description(repo: &Repository, id: ObjectId) -> Result<String> {
    Ok(file(&repo.find_commit(id)?.tree()?, DESCRIPTION_FILE)?.unwrap_or_default())
}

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

/// What one reviewer has marked reviewed of a change.
#[derive(Clone, Copy, Debug)]
pub struct Reviewed<'a> {
    /// The tip they last reviewed every file at.
    pub whole: Option<RevisionId>,
    /// The tip they marked each file reviewed at since.
    pub files: &'a BTreeMap<RepoPath, RevisionId>,
}

/// What a change's forge change says of it; see [`Change::forge`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForgeChange {
    pub title: Option<String>,
    pub parents: BTreeSet<ChangeId>,
    pub description: Option<String>,
}

/// A change as of one instant: what its log folds to, and where its branch points.
#[derive(Clone, Debug)]
pub struct Change<'txn> {
    pub(crate) txn: &'txn Transaction<'txn>,
    pub(crate) id: ChangeId,
    commit: Option<ObjectId>,
    /// The revision the change is at. An open change's is where its branch points: the local
    /// branch, or origin's as last fetched for a change with none here. An archived change's is
    /// what its archive recorded, whatever has become of its branch; one whose archive recorded
    /// none is at its branch as an open one is. Every change is at one; see [`Self::load`].
    // DONE(joel): every question of the branch fails on such a change only once asked, so what
    // needs a branch without asking anything of it calls [`Self::tip`] only to fail; a change
    // that always has a branch would say so up front.
    //
    // joel: Agree, it seems like we should always require the tip to be there, re: our discussion about invariants
    // earlier. Something without a tip is not a change.
    //
    // claude: `definite-tip`, up the stack, does that: this becomes a plain `RevisionId`, and a log with no tip
    // loads as no change. It waits for `origin-tips` and `archive-tip`, which are what give every change one.
    pub(crate) tip: RevisionId,
    /// Where the local branch points, which only a change written to or checked out here has.
    /// An open change with one is at it; an archived change need not be.
    local: Option<RevisionId>,
    pub title: Option<String>,
    pub description: Option<String>,
    // TODO(joel): only [`Self::archive`] and [`Self::unarchive`] keep the tip in step with this,
    // which being public does not hold anything else to.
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

impl<'txn> Change<'txn> {
    /// Whether the change lands into nothing, as a trunk does.
    pub fn is_root(&self) -> bool { self.parents.is_empty() }

    /// The land the change is archived by: its latest, while it stays archived where that landed
    /// it. One reopened or committed to since is a change like any other again.
    pub fn landed_at(&self) -> Option<&Landed> {
        self.landed.as_ref().filter(|landed| self.archived && landed.revision == self.tip)
    }

    /// A change with nothing logged, as read from `commit` before anything in it is applied,
    /// at `tip`, with its local branch at `local`.
    pub fn new(
        txn: &'txn Transaction<'txn>,
        id: ChangeId,
        commit: Option<ObjectId>,
        tip: RevisionId,
        local: Option<RevisionId>,
    ) -> Self {
        Self {
            txn,
            id,
            commit,
            tip,
            local,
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

<<<<<<< definite-tip
    /// A change named `id` that is yet to be, at `tip` with nothing logged; see
    /// [`Store::create`](crate::Store::create).
    pub fn create(txn: &'txn Transaction<'txn>, id: ChangeId, tip: RevisionId) -> Self {
        Self::new(txn, id, None, tip, Some(tip))
||||||| base
    /// The revision the change is at. One with none fails as finding its branch does.
    pub fn tip(&self) -> Result<RevisionId> {
        Ok(self.tip.ok_or_else(|| NotFound { name: self.id.branch_ref().as_bstr().to_owned() })?)
=======
    /// A change named `id` that is yet to be, at `tip` with nothing logged; see
    /// [`Store::create`](crate::Store::create).
    pub fn create(txn: &'txn Transaction<'txn>, id: ChangeId, tip: RevisionId) -> Self {
        Self::new(txn, id, None, Some(tip), Some(tip))
    }

    /// The revision the change is at. One with none fails as finding its branch does.
    pub fn tip(&self) -> Result<RevisionId> {
        Ok(self.tip.ok_or_else(|| NotFound { name: self.id.branch_ref().as_bstr().to_owned() })?)
>>>>>>> create-path
    }

    /// The revision the change is at.
    pub fn tip(&self) -> RevisionId { self.tip }

    /// Where the local branch points; `None` for a change with none.
    pub fn local(&self) -> Option<RevisionId> { self.local }

    /// Have the change's local branch, as checking it out takes: one with none gets it at the tip.
    pub fn keep_local(&mut self) { self.local = Some(self.local.unwrap_or(self.tip)); }

    /// Archive the change where it is, which it then stays at.
    pub fn archive(&mut self) { self.archived = true; }

    /// Open the change again, at its branch as any open change is. One with no branch left, here
    /// or on origin, gets a local one back where its archive left it.
    // TODO-someday(joel): a branch left behind the archive's tip, as origin's is when the archive
    // was of commits never pushed, takes the change back there.
    pub fn unarchive(&mut self) -> Result<()> {
        self.archived = false;
        let branch = match self.local {
            Some(local) => Some(local),
            None => branch(&self.txn.repo, &self.id.origin_branch_ref())?,
        };
        match branch {
            Some(tip) => self.tip = tip,
            None => self.local = Some(self.tip),
        }
        Ok(())
    }

    /// This change as it would be with its branch at `tip`.
<<<<<<< definite-tip
    pub fn at(&self, tip: RevisionId) -> Self { Self { tip, ..self.clone() } }

    /// Move the branch to `tip`. Only a local branch is written, so a tip set here is one's.
||||||| base
    pub fn at(&self, tip: RevisionId) -> Self { Self { tip: Some(tip), ..self.clone() } }

    /// Start the branch at `tip`. A change whose branch exists, here or on origin, is refused:
    /// gix's `MustNotExist` lets a ref be rewritten to the value it already has, which would pass
    /// creating a change twice off as a success.
    pub fn create(&mut self, tip: RevisionId) -> Result<()> {
        if self.tip.is_some() {
            Err(format!("{} already exists", self.id))?;
        }
        self.set(tip);
        Ok(())
    }

    /// Move the branch to `tip`.
=======
    pub fn at(&self, tip: RevisionId) -> Self { Self { tip: Some(tip), ..self.clone() } }

    /// Move the branch to `tip`.
>>>>>>> create-path
    pub fn move_to(&mut self, tip: RevisionId) {
        self.tip = tip;
        self.local = Some(tip);
    }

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

    /// The one parent this change lands into.
    pub fn landing_parent(&self) -> Result<ChangeId> {
        match self.parents.iter().collect::<Vec<_>>().as_slice() {
            [] => Err(format!("{} cannot land while it has no parents", self.id))?,
            [_, _, ..] => Err(format!("{} cannot land while it has multiple parents", self.id))?,
            [parent] => Ok((*parent).clone()),
        }
    }

    /// What fixing the parents leaves: archived ones, and those that are no change, replaced by
    /// their own parents, and those already an ancestor of another dropped. An archived change's
    /// parents are what it landed into, so stay as they are.
    pub fn fixed_parents(&self) -> Result<BTreeSet<ChangeId>> {
        if self.archived {
            return Ok(self.parents.clone());
        }

        let mut candidates = BTreeSet::new();
        let mut frontier: Vec<_> = self.parents.iter().cloned().collect();
        while let Some(candidate_id) = frontier.pop() {
            match self.txn.find(&candidate_id)? {
                Some(candidate) if !candidate.archived => drop(candidates.insert(candidate_id)),
                Some(_) | None => frontier.extend(self.txn.parents(&candidate_id)?),
            }
        }
        self.txn.maximal_changes(&candidates)
    }

    /// Find `id`'s branch, origin's as last fetched where there is none here, fold its log and
    /// read its description, which is the head's file whatever a forge event set it to along the
    /// way. One its log leaves archived is at the tip the archive recorded, if it did, rather
    /// than at its branch.
    ///
    /// `None` when `id` names no change: a change is what has a tip so found. A log left with
    /// neither a branch nor a tip its archive recorded is no change, though it is kept, so that
    /// the change is back as it was once its branch is.
    // TODO(joel): a branch made with git under the name of such a log takes the log for its own,
    // review and all, whatever its commits; only creating a change under the name is refused.
    pub fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Option<Self>> {
        let local = branch(&txn.repo, &id.branch_ref())?;
        let branch = match local {
            Some(local) => Some(local),
            None => branch(&txn.repo, &id.origin_branch_ref())?,
        };
        let Some(commit) = Log::load(txn, id)?.head else {
            return Ok(branch.map(|tip| Change::new(txn, id.to_owned(), None, tip, local)));
        };
        let tree = txn.repo.find_commit(commit)?.tree()?;
        let folded = folded(&txn.repo, commit)?;
        let actions = || folded.iter().flat_map(|commit| &commit.actions);
        // Folded apart from the rest, the change being built at its tip. An archive recording no
        // tip changes nothing of where an archived change is.
        let archived_at = actions().fold(None, |archived_at, action| match action {
            LogAction::Archive { tip } => Some(*tip),
            LogAction::Unarchive => None,
            _ => archived_at,
        });
        let Some(tip) = archived_at.or(branch) else { return Ok(None) };
        let mut change = Change::new(txn, id.to_owned(), Some(commit), tip, local);
        for action in actions() {
            change.apply(action);
        }
        change.description = file(&tree, DESCRIPTION_FILE)?.filter(|text| !text.is_empty());
        Ok(Some(change))
    }

    /// This change as the land that `commit` made left it: what its log folds to up to that
    /// land, so with whatever was written without seeing the land yet folds before it, and its
    /// branch at the tip that landed. It reads as archived even where the land left it open, so
    /// that it stays measured against what the land recorded; see [`Self::landed_at`]. Its
    /// description is the file as the latest of Cabaret's own writes folded by then had it, forge
    /// events holding none.
    pub fn at_land(&self, commit: RevisionId) -> Result<Self> {
        let txn = self.txn;
        let folded = self.commit.map(|head| folded(&txn.repo, head)).transpose()?.unwrap_or_default();
        let land = |action: &LogAction| match action {
            LogAction::Land { revision, commit: landed, .. } if *landed == commit => Some(*revision),
            _ => None,
        };
        let revision = folded
            .iter()
            .flat_map(|log_commit| &log_commit.actions)
            .find_map(land)
            .ok_or_else(|| format!("{} never landed as {commit}", self.id))?;
        let mut change = Change::new(txn, self.id.clone(), self.commit, revision, None);
        for log_commit in &folded {
            if let (None, Some(description)) = (&log_commit.forge_event, log_commit.description) {
                let text = String::from_utf8(txn.repo.find_blob(description)?.take_data())?;
                change.description = Some(text).filter(|text| !text.is_empty());
            }
            for action in &log_commit.actions {
                change.apply(action);
                if land(action).is_some() {
                    change.archived = true;
                    return Ok(change);
                }
            }
        }
        unreachable!("the land was found above")
    }

    /// Whether the log records a land of this change that `commit` made, so that
    /// [`Self::at_land`] can read it.
    pub fn records_land(&self, commit: RevisionId) -> Result<bool> {
        let folded = self.commit.map(|head| folded(&self.txn.repo, head)).transpose()?.unwrap_or_default();
        let mut actions = folded.iter().flat_map(|log_commit| &log_commit.actions);
        Ok(actions.any(|action| matches!(action, LogAction::Land { commit: landed, .. } if *landed == commit)))
    }

    /// This change as its forge change has it: what its forge events alone fold to, in the
    /// forge's own order. `None` when its log holds none, so no forge change is known for it.
    /// Where this differs from the change itself, a write here has yet to reach the forge.
    // DONE(joel): only the title, parents and description are the forge's; the branch, and all
    // else a change answers, come along meaning nothing.
    //
    // joel: I'm not sure what this comment is getting at. Do you think the return type should be different?
    //
    // claude: Yes. Its two callers read only the title, parents and description, yet get a whole `Change` whose
    // tip, review and owners are this change's or empty, not the forge's. A struct of those three fields would say
    // what it is; `definite-tip` makes it one, where a tip that means nothing can no longer be passed off.
    pub fn forge(&self) -> Result<Option<ForgeChange>> {
        let Some(head) = self.commit else { return Ok(None) };
        let mut events: Vec<_> =
            commits(&self.txn.repo, head)?.into_iter().filter(|(_, commit)| commit.forge_event.is_some()).collect();
        if events.is_empty() {
            return Ok(None);
        }
        events.sort_by_key(|(id, commit)| commit.fold_order(*id));
        let mut forge = Change::new(self.txn, self.id.clone(), self.commit, self.tip, self.local);
        for action in events.iter().flat_map(|(_, commit)| &commit.actions) {
            forge.apply(action);
        }
        Ok(Some(ForgeChange { title: forge.title, parents: forge.parents, description: forge.description }))
    }

    fn apply(&mut self, action: &LogAction) {
        match action {
            LogAction::AddOwner { owner } => {
                self.owners.insert(owner.clone());
            }
            LogAction::AddParent { parent } => {
                self.parents.insert(parent.clone());
            }
            LogAction::Archive { .. } | LogAction::ArchiveTipless => self.archived = true,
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
            LogAction::SetDescription { description } => self.description.clone_from(description),
            LogAction::SetForgeAuthor { author } => self.forge_author = Some(author.clone()),
            LogAction::SetPermanent { permanent } => self.permanent = *permanent,
            LogAction::SetReviewing { reviewing } => self.reviewing = *reviewing,
            LogAction::SetTitle { title } => self.title.clone_from(title),
            LogAction::Unarchive => self.archived = false,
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
            actions.push(match self.archived {
                true => LogAction::Archive { tip: self.tip },
                false => LogAction::Unarchive,
            });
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
        let text = log::render(&actions)?;
        let tree = write_tree(&txn.repo, &text, self.description.as_deref().unwrap_or(""), None)?;

        let referenced: BTreeSet<RevisionId> = actions.iter().filter_map(LogAction::revision).collect();
        let parents = self.commit.map(RevisionId).into_iter().chain(referenced).collect();
        let mut message = text;
        if described {
            message.push_str("edit description\n");
        }
        let commit = txn.commit(tree, parents, message)?;
<<<<<<< definite-tip
        let log = Log { txn, id: self.id.clone(), head: self.commit };
        Ok(Some(log.edit(commit.0, "cabaret: metadata")))
    }
}

/// A log as stored, unfolded, which any name has whether or not it names a change: what joining
/// commits written elsewhere works on, as those may be what make the name a change. Of what a
/// log says it tells only the parents, so that a child lands through a name that is no change.
pub(crate) struct Log<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    /// `None` before the first write.
    head: Option<ObjectId>,
}

impl<'txn> Log<'txn> {
    pub(crate) fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Self> {
        let head = match txn.repo.try_find_reference(&id.log_ref())? {
            Some(reference) => Some(reference.into_fully_peeled_id()?.detach()),
            None => None,
        };
        Ok(Self { txn, id: id.to_owned(), head })
    }

    /// What the log says its change lands into.
    pub(crate) fn parents(&self) -> Result<BTreeSet<ChangeId>> {
        let folded = self.head.map(|head| folded(&self.txn.repo, head)).transpose()?.unwrap_or_default();
        let mut parents = BTreeSet::new();
        for action in folded.iter().flat_map(|commit| &commit.actions) {
            match action {
                LogAction::AddParent { parent } => drop(parents.insert(parent.clone())),
                LogAction::RemoveParent { parent } => drop(parents.remove(parent)),
                _ => {}
            }
        }
        Ok(parents)
||||||| base
        Ok(Some(self.edit(commit.0, "cabaret: metadata")))
=======
        let log = Log { txn, id: self.id.clone(), head: self.commit };
        Ok(Some(log.edit(commit.0, "cabaret: metadata")))
    }
}

/// A log as stored, unfolded: what joining commits written elsewhere works on.
pub(crate) struct Log<'txn> {
    txn: &'txn Transaction<'txn>,
    id: ChangeId,
    /// `None` before the first write.
    head: Option<ObjectId>,
}

impl<'txn> Log<'txn> {
    pub(crate) fn load(txn: &'txn Transaction<'txn>, id: &ChangeIdRef) -> Result<Self> {
        let head = match txn.repo.try_find_reference(&id.log_ref())? {
            Some(reference) => Some(reference.into_fully_peeled_id()?.detach()),
            None => None,
        };
        Ok(Self { txn, id: id.to_owned(), head })
>>>>>>> create-path
    }

    /// The ref edit taking this log to one that has seen origin's, as last fetched:
    /// `None` when it already has, origin's itself when that has seen all of this one, else a
    /// merge of the two. The edit expects the commit this was read from, so a concurrent write
    /// fails rather than being overwritten.
    pub(crate) fn merge_origin(&self) -> Result<Option<RefEdit>> {
        let repo = &self.txn.repo;
        let other = repo.find_reference(&self.id.origin_log_ref())?.peel_to_id()?.detach();
        let Some(local) = self.head else { return Ok(Some(self.edit(other, "cabaret: sync"))) };
        let ours = commits(repo, local)?;
        if ours.contains_key(&other) {
            return Ok(None);
        }
        let theirs = commits(repo, other)?;
        let head = match theirs.contains_key(&local) {
            true => other,
            false => self.merge_commit(local, &ours, other, &theirs)?,
        };
        Ok(Some(self.edit(head, "cabaret: sync")))
    }

    /// A log commit on `local` and `other`, given `ours` and `theirs`, the commits of each. It
    /// takes no actions of its own, as folding orders both sides' already, and merges their
    /// descriptions, keeping conflicts as text, from that of the latest commit both have seen.
    /// Only crossed merges leave several such commits, so taking the latest in fold order will do.
    fn merge_commit(
        &self,
        local: ObjectId,
        ours: &BTreeMap<ObjectId, LogCommit>,
        other: ObjectId,
        theirs: &BTreeMap<ObjectId, LogCommit>,
    ) -> Result<ObjectId> {
        let txn = self.txn;
        let repo = &txn.repo;
        // Both have seen everything before a commit both have seen, so the latest are those no
        // other common commit was written on.
        let common: BTreeMap<_, _> = ours.iter().filter(|(id, _)| theirs.contains_key(*id)).collect();
        let seen: BTreeSet<_> = common.values().flat_map(|commit| &commit.parents).collect();
        let base = common
            .iter()
            .filter(|(id, _)| !seen.contains(**id))
            .max_by_key(|(id, commit)| (commit.time, ***id))
            .map(|(id, _)| **id);

        let author = |id: ObjectId| -> Result<String> { Ok(repo.find_commit(id)?.author()?.email.to_string()) };
        let (local_author, other_author) = (author(local)?, author(other)?);
        let labels = Labels {
            ancestor: Some("base".into()),
            current: Some(local_author.as_str().into()),
            other: Some(other_author.as_str().into()),
        };
        let (current, other_description) = (description(repo, local)?, description(repo, other)?);
        let ancestor = match base {
            Some(base) => description(repo, base)?,
            None => String::new(),
        };
        let options = Options { conflict: diff3(), ..Default::default() };
        let mut merged = Vec::new();
        let mut input = InternedInput::new(&[][..], &[][..]);
        builtin_driver::text(
            &mut merged,
            &mut input,
            labels,
            current.as_bytes(),
            ancestor.as_bytes(),
            other_description.as_bytes(),
            options,
        );

        let tree = write_tree(repo, "", &String::from_utf8(merged)?, None)?;
        Ok(txn.commit(tree, vec![RevisionId(local), RevisionId(other)], "merge\n")?.0)
    }

    /// The ref edit joining those of `events` this log does not yet hold to it, each as
    /// a commit of its own (see [`forge_commit`]) under one that takes no actions; `None` when it
    /// holds them all. The edit expects the commit this was read from, so a concurrent write
    /// fails rather than being overwritten.
    ///
    /// The description becomes what the latest of them set it to, as no write here had seen that.
    /// One set to a text the log has held before is left alone: that is the forge saying back
    /// what was sent to it, which a write since must not lose to.
    // TODO-someday(joel): every log has held an empty description, so one cleared on the forge
    // stays as it is here; telling that from the forge saying back takes a record of what was sent.
    pub(crate) fn import(&self, events: &[ForgeEvent]) -> Result<Option<RefEdit>> {
        let repo = &self.txn.repo;
        let log = match self.head {
            Some(head) => commits(repo, head)?,
            None => BTreeMap::new(),
        };
        let held: BTreeSet<&ForgeEventId> = log.values().filter_map(|commit| commit.forge_event.as_ref()).collect();
        let mut imported = BTreeSet::new();
        let mut set = None;
        for event in events.iter().filter(|event| !held.contains(&event.id)) {
            let commit = forge_commit(repo, event)?;
            imported.insert(RevisionId(commit));
            let description = event.actions.iter().rev().find_map(|action| match action {
                LogAction::SetDescription { description } => Some(description.as_deref().unwrap_or("")),
                _ => None,
            });
            set = set.max(description.map(|description| (event.time, commit, description)));
        }
        if imported.is_empty() {
            return Ok(None);
        }
        let current = match self.head {
            Some(commit) => description(repo, commit)?,
            None => String::new(),
        };
        let mut description = current.as_str();
        if let Some((_, _, set)) = set {
            let blob = repo.write_blob(set)?.detach();
            if log.values().all(|commit| commit.description != Some(blob)) {
                description = set;
            }
        }
        let tree = write_tree(repo, "", description, None)?;
        let parents = self.head.map(RevisionId).into_iter().chain(imported).collect();
        Ok(Some(self.edit(self.txn.commit(tree, parents, "import\n")?.0, "cabaret: import")))
    }

    /// The edit moving the log ref from the commit this was read from to `new`.
    fn edit(&self, new: ObjectId, message: &str) -> RefEdit {
        RefEdit {
            change: RefChange::Update {
                log: LogChange { mode: RefLog::AndReference, force_create_reflog: false, message: message.into() },
                expected: match self.head {
                    Some(previous) => PreviousValue::MustExistAndMatch(Target::Object(previous)),
                    None => PreviousValue::MustNotExist,
                },
                new: Target::Object(new),
            },
            name: self.id.log_ref(),
            deref: false,
        }
    }
}
