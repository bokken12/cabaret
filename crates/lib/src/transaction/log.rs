//! How a change's log is stored: behind a ref, as a graph of commits each holding one write's
//! actions, see [`cabaret_types::log`], beside the description as a file of its own so git merges
//! edits to it. What the actions amount to is [`Change`](super::Change)'s to say;
//! nothing here asks for the change's branch, which a log fetched from elsewhere can precede.

use std::collections::{BTreeMap, BTreeSet, btree_map};

use cabaret_types::{
    ChangeId, ChangeIdRef, ForgeChangeId, ForgeEventId, Result, RevisionId, TimestampS, TreeId,
    log::{self, EventPlace, ForgeEvent, Format, LogAction, RecordedEvent},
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

use super::{Transaction, archive, peeled, signature, tree::diff3, write_commit};

const ACTIONS_FILE: &str = "actions.jsonl";
/// Always present, empty for no description, so clearing it on one device while editing it on
/// another merges as a text conflict rather than a modify/delete one.
const DESCRIPTION_FILE: &str = "description.md";
/// Present only in a commit imported from a forge, naming the event it records.
const FORGE_EVENT_FILE: &str = "forge-event";
/// Names the format the commit is written in, see [`Format::named`].
const FORMAT_FILE: &str = "format";

/// The text of `name` in `tree`, or `None` when no file is there.
pub(super) fn file(tree: &Tree<'_>, name: &str) -> Result<Option<String>> {
    let Some(entry) = tree.find_entry(name) else { return Ok(None) };
    let mut blob = entry.object()?.try_into_blob()?;
    Ok(Some(String::from_utf8(blob.take_data())?))
}

/// One commit of a log: the actions it took, and the log commits it was written on.
pub(crate) struct LogCommit {
    /// When it was written, or the forge event it records happened.
    pub(crate) time: TimestampS,
    parents: Vec<ObjectId>,
    pub(crate) actions: Vec<LogAction>,
    /// The forge event this records. Such a commit has no parents, since nothing of the importing
    /// log goes into it: every device importing the event writes the same commit.
    pub(crate) forge_event: Option<RecordedEvent>,
    /// The blob of its description file.
    pub(crate) description: Option<ObjectId>,
}

impl LogCommit {
    /// Every parent of a log commit is another log commit except the revisions its actions refer
    /// to, see [`LogAction::revisions`].
    fn read(repo: &Repository, id: ObjectId) -> Result<Self> {
        let commit = repo.find_commit(id)?;
        let tree = commit.tree()?;
        let named = file(&tree, FORMAT_FILE)?.ok_or_else(|| format!("log commit {id} has no {FORMAT_FILE}"))?;
        let format = Format::named(&named).ok_or_else(|| {
            format!("log commit {id} is written in format {named}, which takes a newer Cabaret than this one to read")
        })?;
        let text = file(&tree, ACTIONS_FILE)?.ok_or_else(|| format!("log commit {id} has no {ACTIONS_FILE}"))?;
        let actions = log::parse(format, &text)?;
        let forge_event = file(&tree, FORGE_EVENT_FILE)?.map(|event| log::parse_event(format, &event)).transpose()?;
        let referenced: BTreeSet<ObjectId> =
            actions.iter().flat_map(LogAction::revisions).map(ObjectId::from).collect();
        let parents: Vec<ObjectId> = commit.parent_ids().map(gix::Id::detach).collect();
        // The first format's lands took no parent for the revision that landed.
        if format != Format::V1
            && let Some(missing) = referenced.iter().find(|revision| !parents.contains(revision))
        {
            Err(format!("log commit {id} refers to {missing} without taking it as a parent"))?;
        }
        let parents: Vec<ObjectId> = parents.into_iter().filter(|parent| !referenced.contains(parent)).collect();
        if forge_event.is_some() && !parents.is_empty() {
            Err(format!("log commit {id} records a forge event, so cannot have been written on other commits"))?;
        }
        let description = tree.find_entry(DESCRIPTION_FILE).map(|entry| entry.object_id());
        Ok(Self { time: commit.time()?.seconds, parents, actions, forge_event, description })
    }

    /// Where this folds among the commits whose parents are all folded: forge events last, those of
    /// one second in the forge's order where their format says it, and any tie left broken by `id`.
    fn fold_order(&self, id: ObjectId) -> (bool, TimestampS, Option<EventPlace>, ObjectId) {
        (self.forge_event.is_some(), self.time, self.forge_event.as_ref().and_then(|event| event.place), id)
    }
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
/// can mean to change it. An event several commits record, as devices that import it at once may
/// write it differently, happened once, so only the first counts: a later one could undo what was
/// written knowing of the first.
pub(crate) fn folded(repo: &Repository, head: ObjectId) -> Result<Vec<LogCommit>> {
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
    let mut events = BTreeSet::new();
    let mut folded = Vec::new();
    while let Some((.., id)) = ready.pop_first() {
        let commit = commits.remove(&id).expect("each commit is ready once");
        if commit.forge_event.as_ref().is_none_or(|event| events.insert(event.id.clone())) {
            folded.push(commit);
        }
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
pub(crate) fn write_tree(
    repo: &Repository,
    actions: &str,
    description: &str,
    forge_event: Option<&ForgeEvent>,
) -> Result<TreeId> {
    let forge_event = forge_event.map(log::render_event).transpose()?;
    let mut files = vec![
        (ACTIONS_FILE, actions.to_owned()),
        (DESCRIPTION_FILE, description.to_owned()),
        (FORMAT_FILE, log::LATEST.name().to_owned()),
    ];
    files.extend(forge_event.map(|event| (FORGE_EVENT_FILE, event)));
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

/// The latest commit of `id`'s log, from origin's archive where it has no ref of its own; `None`
/// before the change's first write.
pub(crate) fn head(repo: &Repository, id: &ChangeIdRef) -> Result<Option<ObjectId>> {
    Ok(match repo.try_find_reference(&id.log_ref())? {
        Some(reference) => Some(peeled(repo, reference)?.0),
        None => archive::head(repo, id)?,
    })
}

/// The number of the latest forge change that the log ending at `head` holds events of, and what
/// those did, in the forge's own order; `None` when it holds none. Events that do not say which
/// forge change they are of are taken for its, and the number is `None` when none say.
pub(crate) fn forge_actions(
    repo: &Repository,
    head: ObjectId,
) -> Result<Option<(Option<ForgeChangeId>, Vec<LogAction>)>> {
    let mut events = Vec::new();
    for commit in folded(repo, head)? {
        if let Some(event) = commit.forge_event {
            events.push((event.place.map(|place| place.forge_change), commit.actions));
        }
    }
    let Some(latest) = events.iter().map(|(number, _)| *number).max() else { return Ok(None) };
    events.retain(|(number, _)| number.is_none() || *number == latest);
    Ok(Some((latest, events.into_iter().flat_map(|(_, actions)| actions).collect())))
}

/// The log commit recording `event`, written from nothing but the event so that it is the same
/// commit on every device.
fn forge_commit(repo: &Repository, event: &ForgeEvent) -> Result<RevisionId> {
    let text = log::render(&event.actions)?;
    let revisions: BTreeSet<RevisionId> = event.actions.iter().flat_map(LogAction::revisions).collect();
    let signature = signature(&event.author, gix::date::Time { seconds: event.time, offset: 0 });
    write_commit(repo, signature, write_tree(repo, &text, "", Some(event))?, revisions, text)
}

/// The description as the log commit `id` has it, empty for none.
pub(crate) fn description(repo: &Repository, id: ObjectId) -> Result<String> {
    Ok(file(&repo.find_commit(id)?.tree()?, DESCRIPTION_FILE)?.unwrap_or_default())
}

/// Whether the log ending at `head` holds all of the one ending at `other`.
fn holds(repo: &Repository, head: ObjectId, other: ObjectId) -> Result<bool> {
    Ok(head == other || commits(repo, head)?.contains_key(&other))
}

/// The ref edit bringing `id`'s log level with origin's archive, as last fetched: `None` when it
/// has no ref of its own here or has seen all the archive holds of it, its deletion when the
/// archive holds all of it, else a merge of the two.
pub(crate) fn merge_archived(txn: &Transaction<'_>, id: &ChangeIdRef) -> Result<Option<RefEdit>> {
    let repo = &txn.repo;
    let Some(own) = repo.try_find_reference(&id.log_ref())? else { return Ok(None) };
    let own = peeled(repo, own)?.0;
    let Some(archived) = archive::head(repo, id)? else { return Ok(None) };
    if !holds(repo, archived, own)? {
        return merge(txn, id, archived);
    }
    Ok(Some(delete(id.log_ref(), own)))
}

/// The edit deleting the ref `name`, which is to be at `at`.
pub(crate) fn delete(name: FullName, at: ObjectId) -> RefEdit {
    RefEdit {
        change: RefChange::Delete {
            expected: PreviousValue::MustExistAndMatch(Target::Object(at)),
            log: RefLog::AndReference,
        },
        name,
        deref: false,
    }
}

/// [`merge`] of origin's log for `id`, as last fetched.
pub(crate) fn merge_origin(txn: &Transaction<'_>, id: &ChangeIdRef) -> Result<Option<RefEdit>> {
    let other = peeled(&txn.repo, txn.repo.find_reference(&id.origin_log_ref())?)?.0;
    merge(txn, id, other)
}

/// The ref edit taking `id`'s log to one that has seen the one ending at `other`: `None` when it
/// already has, `other` itself when that has seen all of this one, else a merge of the two. The
/// edit expects the head this read, so a concurrent write fails rather than being overwritten.
fn merge(txn: &Transaction<'_>, id: &ChangeIdRef, other: ObjectId) -> Result<Option<RefEdit>> {
    let repo = &txn.repo;
    let Some(local) = head(repo, id)? else { return edit(repo, id, None, other, "cabaret: sync").map(Some) };
    let ours = commits(repo, local)?;
    if ours.contains_key(&other) {
        return Ok(None);
    }
    let theirs = commits(repo, other)?;
    let merged = match theirs.contains_key(&local) {
        true => other,
        false => merge_commit(txn, local, &ours, other, &theirs)?,
    };
    edit(repo, id, Some(local), merged, "cabaret: sync").map(Some)
}

/// A log commit on `local` and `other`, given `ours` and `theirs`, the commits of each. It
/// takes no actions of its own, as folding orders both sides' already, and merges their
/// descriptions, keeping conflicts as text, from that of the latest commit both have seen.
/// Only crossed merges leave several such commits, so taking the latest in fold order will do.
fn merge_commit(
    txn: &Transaction<'_>,
    local: ObjectId,
    ours: &BTreeMap<ObjectId, LogCommit>,
    other: ObjectId,
    theirs: &BTreeMap<ObjectId, LogCommit>,
) -> Result<ObjectId> {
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

/// The ref edit joining those of `events` that `id`'s log does not yet hold to it, each as a
/// commit of its own (see [`forge_commit`]) under one join; `None` when it holds
/// them all. The edit expects the head this read, so a concurrent write fails rather than being
/// overwritten.
///
/// The description becomes what the latest of them set it to, as no write here had seen that.
/// One set to a text the log has held before is left alone: that is the forge saying back
/// what was sent to it, which a write since must not lose to. The join takes the actions that
/// keep other such writes; see [`outlasting`].
// TODO-someday(joel): every log has held an empty description, so one cleared on the forge
// stays as it is here; telling that from the forge saying back takes a record of what was sent.
pub(crate) fn import(txn: &Transaction<'_>, id: &ChangeIdRef, events: &[ForgeEvent]) -> Result<Option<RefEdit>> {
    let repo = &txn.repo;
    let latest = head(repo, id)?;
    let log = match latest {
        Some(head) => commits(repo, head)?,
        None => BTreeMap::new(),
    };
    let held: BTreeSet<&ForgeEventId> =
        log.values().filter_map(|commit| commit.forge_event.as_ref()).map(|event| &event.id).collect();
    let mut new: Vec<_> = events.iter().filter(|event| !held.contains(&event.id)).collect();
    new.sort_by_key(|event| (event.time, event.place));
    let mut imported = BTreeSet::new();
    let mut set = None;
    for event in &new {
        let commit = forge_commit(repo, event)?;
        imported.insert(commit);
        let description = event.actions.iter().rev().find_map(|action| match action {
            LogAction::SetDescription { description } => Some(description.as_deref().unwrap_or("")),
            _ => None,
        });
        set = set.max(description.map(|description| (event.time, event.place, description)));
    }
    if imported.is_empty() {
        return Ok(None);
    }
    let current = latest.map(|head| description(repo, head)).transpose()?.unwrap_or_default();
    let mut description = current.as_str();
    if let Some((.., set)) = set {
        let blob = repo.write_blob(set)?.detach();
        if log.values().all(|commit| commit.description != Some(blob)) {
            description = set;
        }
    }
    let before = latest.map(|head| folded(repo, head)).transpose()?.unwrap_or_default();
    let kept = outlasting(id, &before, &new);
    let actions = log::render(&kept)?;
    let tree = write_tree(repo, &actions, description, None)?;
    let revisions = kept.iter().flat_map(LogAction::revisions);
    let parents = latest.map(RevisionId).into_iter().chain(imported).chain(revisions).collect();
    edit(repo, id, latest, txn.commit(tree, parents, format!("import\n{actions}").as_str())?.0, "cabaret: import")
        .map(Some)
}

/// What an action sets that exporting tells the forge, so that the forge says it back.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Exported {
    Archived,
    Title,
    /// Told only by opening a forge change, which a change has once up for review.
    Reviewing,
    Parent(ChangeId),
}

impl Exported {
    fn set_by(action: &LogAction) -> Option<Self> {
        match action {
            LogAction::Archive { .. } | LogAction::Unarchive => Some(Self::Archived),
            LogAction::SetTitle { .. } => Some(Self::Title),
            LogAction::SetReviewing { .. } => Some(Self::Reviewing),
            LogAction::AddParent { parent } | LogAction::RemoveParent { parent } => Some(Self::Parent(parent.clone())),
            _ => None,
        }
    }
}

/// Whether the forge doing `event` says back `written`, an action taken on `id` here.
fn says_back(id: &ChangeIdRef, event: &LogAction, written: &LogAction) -> bool {
    match (event, written) {
        // Wherever the branch was by the time the forge closed it.
        (LogAction::Archive { .. }, LogAction::Archive { .. }) => true,
        // An untitled change is exported under its id.
        (LogAction::SetTitle { title: Some(title) }, LogAction::SetTitle { title: None }) => *title == id.to_string(),
        _ => event == written,
    }
}

/// The actions that keep what was written to the log of `id`, whose commits are `before` in fold
/// order, from being undone by `events`, new to it and in order. An event beats whatever was
/// written without seeing it, but one by the app exporting what the log said is no news: what was
/// written here since the forge last set the same thing stands, where the event says back any of
/// it, or opens the forge change. A merge is never said back, as landing waits for the forge.
// TODO-someday(joel): a person's token exports as that person, whose own doings on the forge are
// then not told apart, so what it exports still undoes what was written before it was imported.
fn outlasting(id: &ChangeIdRef, before: &[LogCommit], events: &[&ForgeEvent]) -> Vec<LogAction> {
    // What was written here since the forge last set each.
    let mut written: BTreeMap<Exported, Vec<LogAction>> = BTreeMap::new();
    for commit in before {
        for action in &commit.actions {
            let Some(exported) = Exported::set_by(action) else { continue };
            if commit.forge_event.is_some() {
                written.remove(&exported);
            } else {
                written.entry(exported).or_default().push(action.clone());
            }
        }
    }
    let mut kept = BTreeMap::new();
    for ForgeEvent { by_app, actions, .. } in events {
        let has = |sought: fn(&LogAction) -> bool| actions.iter().any(sought);
        // Nothing but opening one both titles it and has it open.
        let opens = has(|action| matches!(action, LogAction::Unarchive))
            && has(|action| matches!(action, LogAction::SetTitle { .. }));
        let merges = has(|action| matches!(action, LogAction::Land { .. }));
        for action in actions {
            let Some(exported) = Exported::set_by(action) else { continue };
            kept.remove(&exported);
            let ours = written.remove(&exported).unwrap_or_default();
            let Some(last) = ours.last().filter(|_| *by_app && !merges) else { continue };
            let said = exported != Exported::Reviewing && ours.iter().any(|ours| says_back(id, action, ours));
            if !opens && !said {
                continue;
            }
            if !says_back(id, action, last) {
                kept.insert(exported.clone(), last.clone());
            }
            written.insert(exported, vec![last.clone()]);
        }
    }
    kept.into_values().collect()
}

/// The edit moving `id`'s log from `previous`, its head as read, to `new`. A log read from origin's
/// archive gets a ref of its own again.
pub(crate) fn edit(
    repo: &Repository,
    id: &ChangeIdRef,
    previous: Option<ObjectId>,
    new: ObjectId,
    message: &str,
) -> Result<RefEdit> {
    let own = repo.try_find_reference(&id.log_ref())?.is_some();
    Ok(RefEdit {
        change: RefChange::Update {
            log: LogChange { mode: RefLog::AndReference, force_create_reflog: false, message: message.into() },
            expected: match previous.filter(|_| own) {
                Some(previous) => PreviousValue::MustExistAndMatch(Target::Object(previous)),
                None => PreviousValue::MustNotExist,
            },
            new: Target::Object(new),
        },
        name: id.log_ref(),
        deref: false,
    })
}
