//! The changes that concern someone, with the facts of each that say why.
// CR-someday(joel): clean up?

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    num::NonZeroUsize,
};

use cabaret_config::SyncedAt;
use cabaret_page::NextStep;
use cabaret_types::{ChangeId, Cr, CrKind, Identity, Result, Reviewing, RevisionId, WorkspaceId};
use serde::Serialize;
use ts_rs::TS;

use crate::{
    cabaret::{Audience, Cabaret, checked_out, landed_left, next_step},
    crs,
    transaction::{Change, Transaction},
    version::Version,
    workspace::is_dedicated,
};

/// The changes that concern `viewer`, and every ancestor of those.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Concerns {
    pub viewer: Identity,
    pub version: Version,
    /// The parent of a new change unless told otherwise.
    pub trunk: ChangeId,
    /// By id, each as it now is before as lands left it.
    pub changes: Vec<Concern>,
}

/// When this repository was last level with origin.
#[derive(Debug, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Freshness {
    /// It has no origin to be behind.
    Alone,
    Never,
    /// In seconds since the epoch.
    At {
        at: i64,
    },
}

/// A change with what of it concerns the viewer; one of which nothing does is there as an ancestor.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Concern {
    pub change: ChangeId,
    /// The land it is shown as left by, being one it has since moved on from.
    pub land: Option<RevisionId>,
    pub title: Option<String>,
    pub archived: bool,
    pub owners: BTreeSet<Identity>,
    /// Whether the viewer has endorsed it.
    pub endorsed: bool,
    /// Those of its parents that are changes, each among [`Concerns::changes`] as it now is.
    pub parents: BTreeSet<ChangeId>,
    /// What the viewer is to do about it.
    pub task: Option<Task>,
    /// What there is to do about it next, whoever is to, where the viewer is one of its owners and it is not done
    /// with.
    pub shepherding: Option<Shepherding>,
    /// How many `CR`s it adds that ask the viewer.
    pub asking: usize,
    /// How many `CR`s it adds that the viewer wrote for others to act on.
    pub awaited: usize,
    pub workspace: Option<CheckedOutAt>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Shepherding {
    /// Nothing for a change that never lands.
    pub next_step: Option<NextStep>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub what: What,
    pub urgency: Urgency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum What {
    Review {
        #[ts(as = "usize")]
        files: NonZeroUsize,
    },
    Endorse,
    FixCrs,
    /// Take its next step, as an owner.
    NextStep,
}

/// How soon a task wants the viewer, least first: by how much it holds others up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Urgency {
    /// Review no land waits for.
    CatchUp,
    /// The viewer's own to move along.
    Chore,
    /// A land waits for the viewer's review or endorsement, among others'.
    Shared,
    /// A land waits for the review or endorsement of the viewer alone.
    Sole,
    /// The viewer's to mend before others can build on it or review it; see [`NextStep::blocked`].
    Broken,
    /// Someone else's `CR` asks the viewer.
    Asked,
}

/// Where a change is checked out on this device.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CheckedOutAt {
    /// From the directory workspaces are laid out in, when under it.
    pub path: String,
    pub state: WorkspaceState,
    /// Whether it is the one the asker has open.
    pub here: bool,
    pub role: WorkspaceRole,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceState {
    Clean,
    /// Holding changes not yet committed.
    Uncommitted,
    /// Its directory is gone, leaving it to be pruned.
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceRole {
    /// The repository's own, which cannot be deleted.
    Main,
    /// One change's own; see [`Cabaret::workspace_is_dedicated`].
    Dedicated,
    /// One to switch between changes.
    Shared,
}

/// Every open change, by id.
#[derive(Debug, Serialize, TS)]
pub struct OpenChanges {
    pub version: Version,
    pub open: Vec<OpenChange>,
}

/// A change that can be the parent or the child of others.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OpenChange {
    pub change: ChangeId,
    pub title: Option<String>,
    pub parents: BTreeSet<ChangeId>,
    pub owners: BTreeSet<Identity>,
}

impl Concern {
    fn of(change: &Change<'_>, viewer: &Identity, known: &BTreeMap<ChangeId, &Change<'_>>) -> Self {
        Self {
            change: change.id().to_owned(),
            land: None,
            title: change.title.clone(),
            archived: change.archived,
            owners: change.owners.clone(),
            endorsed: change.endorsers.contains(viewer),
            parents: change.parents.iter().filter(|parent| known.contains_key(*parent)).cloned().collect(),
            task: None,
            shepherding: None,
            asking: 0,
            awaited: 0,
            workspace: None,
        }
    }

    fn concerns(&self) -> bool {
        self.task.is_some() || self.shepherding.is_some() || self.awaited > 0 || self.workspace.is_some()
    }
}

impl Cabaret {
    /// The changes waiting on whoever this acts as: those up for review with files they have left to
    /// review, open or landed, since review left on a change stays due after its land, whatever has
    /// become of the change since; the open ones they own whose next step is theirs to take; and the
    /// open ones adding a `CR` that asks them. The changes they wait on: every open one they own, since
    /// owners are to see those through, and the open ones adding a `CR` they wrote for another to act
    /// on. And, for someone at this device, every change checked out in its workspaces, archived or
    /// not, since those are still active here.
    pub fn concerns(&self) -> Result<Concerns> {
        let viewer = self.identity()?;
        let version = self.version(None)?;
        let changes = self.store.query(|txn| {
            let mut known = BTreeMap::new();
            for id in txn.changes()? {
                known.insert(id.clone(), txn.change(&id)?);
            }
            let mut workspaces = match self.audience {
                Audience::Elsewhere => BTreeMap::new(),
                Audience::Here => checked_out_at(txn, |id| known.contains_key(id))?,
            };
            // TODO-someday(joel): a next step, the files left to review and a workspace's status are each worked out
            // afresh for every change on every request; keep them by the refs they were read from.
            let mut current = BTreeMap::new();
            let mut landed = Vec::new();
            for (id, change) in &known {
                let workspace = workspaces.remove(id);
                current.insert(id.clone(), Concern { workspace, ..concern(txn, change, &viewer, &known)? });
                for (land, version, files) in landed_left(txn, change, &viewer)? {
                    let task = Some(Task { what: What::Review { files }, urgency: Urgency::CatchUp });
                    landed.push(Concern { land: Some(land), task, ..Concern::of(&version, &viewer, &known) });
                }
            }
            let ancestry = with_ancestors(&current, &landed);
            current.retain(|id, _| ancestry.contains(id));
            let mut changes: Vec<Concern> = current.into_values().chain(landed).collect();
            // Stable, so the lands of a change stay in the order they were made.
            changes.sort_by(|a, b| a.change.cmp(&b.change));
            Ok(changes)
        })?;
        Ok(Concerns { viewer, version, trunk: self.trunk()?, changes })
    }

    pub(crate) fn freshness(&self) -> Result<Freshness> {
        Ok(match self.has_origin() {
            // Reloaded, since another instance may have synced since this one read config.
            true => match cabaret_config::get::<SyncedAt>(&self.reloaded()?)? {
                Some(SyncedAt(at)) => Freshness::At { at },
                None => Freshness::Never,
            },
            false => Freshness::Alone,
        })
    }
}

/// The changes among `current` that concern the viewer, or that are ancestors of those or of `landed`.
fn with_ancestors(current: &BTreeMap<ChangeId, Concern>, landed: &[Concern]) -> BTreeSet<ChangeId> {
    let concerning = current.values().filter(|concern| concern.concerns()).map(|concern| concern.change.clone());
    let mut frontier: VecDeque<ChangeId> =
        concerning.chain(landed.iter().flat_map(|concern| concern.parents.iter().cloned())).collect();
    let mut found = BTreeSet::new();
    while let Some(id) = frontier.pop_front() {
        if found.insert(id.clone()) {
            frontier.extend(current[&id].parents.iter().cloned());
        }
    }
    found
}

/// What of `change` as it now is concerns `viewer`.
fn concern<'txn>(
    txn: &'txn Transaction<'txn>,
    change: &Change<'txn>,
    viewer: &Identity,
    known: &BTreeMap<ChangeId, &Change<'txn>>,
) -> Result<Concern> {
    let owner = change.owners.contains(viewer);
    let pending = owner && (!change.archived || txn.pushed_past(change.id())?);
    // Those of a change no longer open went with it, or were dropped.
    let mut crs = if change.archived { Vec::new() } else { crs::added(change)? };
    crs.retain(|cr| cr.kind == CrKind::Now);
    let next_step = if pending { next_step(change, &crs)? } else { None };
    let reviewing = change.up_for_review_by();
    let asked = match owner {
        true => reviewing != Reviewing::None,
        false => reviewing == Reviewing::All,
    };
    // Review left on a change stays due after its land, unlike on one archived unlanded.
    let due = asked && (!change.archived || change.landed_at().is_some());
    let files = if due { NonZeroUsize::new(change.review_diffs(viewer, &[])?.len()) } else { None };
    let asking = crs.iter().filter(|cr| cr.asks(viewer, &change.owners)).count();
    let awaited = crs.iter().filter(|cr| cr.awaited_by(viewer, &change.owners)).count();
    let what = match (next_step.as_ref().filter(|step| step.awaits(viewer)), files) {
        (Some(NextStep::Endorse { .. }), _) => Some(What::Endorse),
        (Some(NextStep::Review { endorsers, .. }), _) if endorsers.contains(viewer) => Some(What::Endorse),
        (Some(NextStep::Review { .. }) | None, Some(files)) => Some(What::Review { files }),
        (Some(NextStep::FixCrs { .. }), _) => Some(What::FixCrs),
        (Some(_), _) => Some(What::NextStep),
        (None, None) => (asking > 0).then_some(What::FixCrs),
    };
    let blocked = next_step.as_ref().is_some_and(NextStep::blocked);
    let task = match what {
        Some(what) => Some(Task { what, urgency: urgency(change, viewer, what, blocked, &crs)? }),
        None => None,
    };
    let shepherding = pending.then_some(Shepherding { next_step });
    Ok(Concern { task, shepherding, asking, awaited, ..Concern::of(change, viewer, known) })
}

/// How soon `viewer` should do `what` about `change`, which adds `crs`, and whose next step is to mend it when
/// `blocked`.
fn urgency(change: &Change<'_>, viewer: &Identity, what: What, blocked: bool, crs: &[Cr]) -> Result<Urgency> {
    // One they left themselves keeps nobody waiting.
    let own = |cr: &Cr| cr.author.as_ref().is_some_and(|author| author.contains(viewer));
    if crs.iter().any(|cr| cr.asks(viewer, &change.owners) && !own(cr)) {
        return Ok(Urgency::Asked);
    }
    match what {
        What::NextStep if blocked => return Ok(Urgency::Broken),
        What::NextStep | What::FixCrs => return Ok(Urgency::Chore),
        What::Review { .. } | What::Endorse => {}
    }
    if change.archived {
        return Ok(Urgency::CatchUp);
    }
    let mut awaited = change.unreviewed()?;
    awaited.extend(change.unendorsed());
    if !awaited.contains(viewer) {
        return Ok(Urgency::CatchUp);
    }
    awaited.extend(crs.iter().flat_map(|cr| cr.asked_of(&change.owners)).cloned());
    Ok(if awaited.len() == 1 { Urgency::Sole } else { Urgency::Shared })
}

/// Where each of the changes `wanted` that is checked out is.
pub(crate) fn checked_out_at<'txn>(
    txn: &'txn Transaction<'txn>,
    wanted: impl Fn(&ChangeId) -> bool,
) -> Result<BTreeMap<ChangeId, CheckedOutAt>> {
    let current = txn.current_workspace()?;
    let at = checked_out(txn, wanted)?.into_iter().map(|(change, (workspace, path, state))| {
        let role = match &workspace {
            WorkspaceId::Main => WorkspaceRole::Main,
            _ if is_dedicated(txn, txn.workspace(workspace.to_ref())?) => WorkspaceRole::Dedicated,
            WorkspaceId::Linked(_) => WorkspaceRole::Shared,
        };
        let here = current.as_ref() == Some(&workspace);
        Ok((change, CheckedOutAt { path: path.display().to_string(), state, here, role }))
    });
    at.collect()
}
