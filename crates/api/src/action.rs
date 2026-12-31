//! What frontends can do to a change.

use std::{collections::BTreeSet, fmt::Write as _};

use cabaret_lib::{
    Cabaret, ChangeAt, ChangeId, Error, Identity, Landing, Pathspec, Rebase, RepoPath, Result, Reviewing, RevisionId,
    safeguard::{Safeguard, SafeguardKind},
};
use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use crate::Call;

/// Someone who could be: [`Identity`] itself reads whatever logs hold.
fn somebody<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Identity, D::Error> {
    let who = String::deserialize(deserializer)?;
    who.parse().map_err(|error: Error| serde::de::Error::custom(format!("{error:?}")))
}

/// One call into the core, as whoever submitted it.
// CR-someday: each is about one change, so this could be a struct of that change and what is done to
// it. That would not fit one about several changes, or about none.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Action {
    /// Mark `paths` reviewed up to `tip`, the tip the reader was shown, so that commits arriving
    /// since are left to review: of the change as it now is, or as the land that the commit
    /// `land` made left it.
    Mark {
        change: ChangeId,
        land: Option<RevisionId>,
        tip: RevisionId,
        #[ts(as = "BTreeSet<RepoPath>")]
        paths: NEBTreeSet<RepoPath>,
    },
    Endorse {
        change: ChangeId,
    },
    Unendorse {
        change: ChangeId,
    },
    /// Merge in every parent it lags behind.
    Rebase {
        change: ChangeId,
    },
    /// Merge it into its parent, through the forge where origin is on one.
    Land {
        change: ChangeId,
    },
    SetReviewing {
        change: ChangeId,
        reviewing: Reviewing,
    },
    Archive {
        change: ChangeId,
    },
    Unarchive {
        change: ChangeId,
    },
    SetPermanent {
        change: ChangeId,
        permanent: bool,
    },
    AddParent {
        change: ChangeId,
        parent: ChangeId,
    },
    RemoveParent {
        change: ChangeId,
        parent: ChangeId,
    },
    /// Replace its archived parents with their own, and drop those that are ancestors of others.
    FixParents {
        change: ChangeId,
    },
    AddOwner {
        change: ChangeId,
        #[serde(deserialize_with = "somebody")]
        owner: Identity,
    },
    RemoveOwner {
        change: ChangeId,
        owner: Identity,
    },
    SetTitle {
        change: ChangeId,
        title: Option<String>,
    },
    SetDescription {
        change: ChangeId,
        description: Option<String>,
    },
}

/// What an action came to.
#[derive(Serialize, TS)]
pub struct Done {
    /// In a line, for whoever asked.
    pub report: String,
    /// The change it made, to be shown instead of where it was asked from.
    pub created: Option<ChangeId>,
    /// Whether what follows from it may go ahead, rather than wait for conflicts or a queue.
    pub complete: bool,
    /// The change whose own workspace it left with nothing more to do.
    pub idle: Option<Idle>,
}

#[derive(Serialize, TS)]
pub struct Idle {
    pub change: ChangeId,
    /// Whether the asker has the workspace open.
    pub here: bool,
}

impl From<String> for Done {
    fn from(report: String) -> Self { Self { report, created: None, complete: true, idle: None } }
}

fn pathspecs(paths: &NEBTreeSet<RepoPath>) -> Vec<Pathspec> { paths.iter().map(Pathspec::literal).collect() }

fn idle(cabaret: &Cabaret, change: &ChangeId) -> Result<Option<Idle>> {
    Ok(cabaret.workspace_left_over(change)?.map(|at| Idle { change: change.clone(), here: at.here }))
}

impl Action {
    pub fn change(&self) -> &ChangeId {
        match self {
            Self::Mark { change, .. }
            | Self::Endorse { change }
            | Self::Unendorse { change }
            | Self::Rebase { change }
            | Self::Land { change }
            | Self::SetReviewing { change, .. }
            | Self::Archive { change }
            | Self::Unarchive { change }
            | Self::SetPermanent { change, .. }
            | Self::AddParent { change, .. }
            | Self::RemoveParent { change, .. }
            | Self::FixParents { change }
            | Self::AddOwner { change, .. }
            | Self::RemoveOwner { change, .. }
            | Self::SetTitle { change, .. }
            | Self::SetDescription { change, .. } => change,
        }
    }

    pub fn perform(&self, cabaret: &Cabaret, allow: &BTreeSet<SafeguardKind>) -> Result<Done> {
        let words = |words: Vec<String>| words.join(", ");
        let called = cabaret.called(self.change())?;
        let report = match self {
            Self::Mark { change, land, tip, paths } => {
                let marked = cabaret.mark(ChangeAt { change, land: *land }, &pathspecs(paths), Some(*tip))?;
                format!("marked {} of {called} reviewed", words(marked.iter().map(ToString::to_string).collect()))
            }
            Self::Endorse { change } => {
                cabaret.endorse(change, allow)?;
                format!("endorsed {called}")
            }
            Self::Unendorse { change } => {
                cabaret.unendorse(change)?;
                format!("withdrew endorsement of {called}")
            }
            Self::Land { change } => match cabaret.land(change, allow)? {
                Landing::Landed { into } => {
                    let report = format!("landed {called} into {}", cabaret.called(&into)?);
                    return Ok(Done { idle: idle(cabaret, change)?, ..report.into() });
                }
                Landing::Queued { into } => {
                    let report = format!("queued {called} to land into {}", cabaret.called(&into)?);
                    return Ok(Done { complete: false, ..report.into() });
                }
            },
            Self::Rebase { change } => {
                let Rebase { merged, conflicts, remaining } = cabaret.rebase(change, None, allow)?;
                let all = |ids: BTreeSet<ChangeId>| -> Result<String> {
                    Ok(words(ids.iter().map(|id| cabaret.called(id)).collect::<Result<_>>()?))
                };
                let mut done = match merged.is_empty() {
                    true => format!("{called} is already up to date"),
                    false => format!("rebased {called} onto {}", all(merged)?),
                };
                if !conflicts.is_empty() {
                    let files = words(conflicts.iter().map(ToString::to_string).collect());
                    write!(done, "; conflicts in {files}, to resolve in a workspace")
                        .expect("writing to a string cannot fail");
                }
                if !remaining.is_empty() {
                    write!(done, " before rebasing again onto {}", all(remaining.clone())?)
                        .expect("writing to a string cannot fail");
                }
                let complete = conflicts.is_empty() && remaining.is_empty();
                return Ok(Done { complete, ..done.into() });
            }
            Self::SetReviewing { change, reviewing } => {
                cabaret.set_reviewing(change, *reviewing, allow)?;
                format!("{called} reviewing: {reviewing}")
            }
            Self::Archive { change } => {
                cabaret.archive(change, allow)?;
                return Ok(Done { idle: idle(cabaret, change)?, ..format!("archived {called}").into() });
            }
            Self::Unarchive { change } => {
                cabaret.unarchive(change, allow)?;
                format!("unarchived {called}")
            }
            Self::SetPermanent { change, permanent } => {
                cabaret.set_permanent(change, *permanent, allow)?;
                format!("{called} is {} permanent", if *permanent { "now" } else { "no longer" })
            }
            Self::AddParent { change, parent } => {
                cabaret.add_parent(change, parent, allow)?;
                format!("added {} as a parent of {called}", cabaret.called(parent)?)
            }
            Self::RemoveParent { change, parent } => {
                cabaret.remove_parent(change, parent, allow)?;
                format!("removed {} as a parent of {called}", cabaret.called(parent)?)
            }
            Self::FixParents { change } => {
                cabaret.fix_parents(change, allow)?;
                let parents = cabaret.snapshot(&**change)?.parents;
                let parents = parents.iter().map(|parent| cabaret.called(parent)).collect::<Result<_>>()?;
                format!("parents of {called} are now {}", words(parents))
            }
            Self::AddOwner { change, owner } => {
                cabaret.add_owner(change, owner)?;
                format!("added {owner} as an owner of {called}")
            }
            Self::RemoveOwner { change, owner } => {
                cabaret.remove_owner(change, owner, allow)?;
                format!("removed {owner} as an owner of {called}")
            }
            Self::SetTitle { change, title } => {
                cabaret.set_title(change, title.clone(), allow)?;
                format!("set the title of {called}")
            }
            Self::SetDescription { change, description } => {
                cabaret.set_description(change, description.clone())?;
                format!("set the description of {called}")
            }
        };
        Ok(report.into())
    }
}

/// Do `action`, passing the safeguards in `allow` should they refuse it.
#[derive(Debug, Deserialize, TS)]
pub struct Perform {
    pub action: Action,
    pub allow: BTreeSet<SafeguardKind>,
}

#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Performed {
    Done(Done),
    /// Nothing was done, for each of these to be allowed first.
    Refused {
        safeguards: Vec<Safeguard>,
    },
}

fn performed(outcome: Result<Done>) -> Result<Performed> {
    match outcome {
        Ok(done) => Ok(Performed::Done(done)),
        Err(Error::Refused(refused)) => Ok(Performed::Refused { safeguards: refused.into_iter().collect() }),
        Err(error) => Err(error),
    }
}

impl Call for Perform {
    type Response = Performed;

    fn answer(self, cabaret: &Cabaret) -> Result<Performed> {
        let Self { action, allow } = self;
        performed(action.perform(cabaret, &allow))
    }

    fn wrote(response: &Performed) -> bool { matches!(response, Performed::Done(_)) }
}

/// Something done in the workspaces of the asker's own device.
#[derive(Debug, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum WorkspaceAction {
    /// Record what its workspace has on disk at `paths`, which has both of those of a file moved.
    Commit {
        change: ChangeId,
        #[ts(as = "BTreeSet<RepoPath>")]
        paths: NEBTreeSet<RepoPath>,
    },
    /// Put `paths` in its workspace back as its tip has them, losing what was there, unless that
    /// is no longer what the reader was `shown`.
    Discard {
        change: ChangeId,
        shown: RevisionId,
        #[ts(as = "BTreeSet<RepoPath>")]
        paths: NEBTreeSet<RepoPath>,
    },
    /// Make a workspace of its own for it.
    AddWorkspace { change: ChangeId },
    /// Delete the workspace it is checked out in.
    RemoveWorkspace { change: ChangeId },
    /// Check it out in the workspace that the asker has open.
    CheckOut { change: ChangeId },
}

impl WorkspaceAction {
    fn perform(&self, cabaret: &Cabaret, allow: &BTreeSet<SafeguardKind>) -> Result<Done> {
        let (Self::Commit { change, .. }
        | Self::Discard { change, .. }
        | Self::AddWorkspace { change }
        | Self::RemoveWorkspace { change }
        | Self::CheckOut { change }) = self;
        let called = cabaret.called(change)?;
        let listed =
            |paths: &NEBTreeSet<RepoPath>| paths.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let report = match self {
            Self::Commit { change, paths } => {
                cabaret.commit(change, &pathspecs(paths), allow)?;
                format!("committed {} to {called}", listed(paths))
            }
            Self::Discard { change, shown, paths } => {
                cabaret.discard_shown(change, paths, *shown)?;
                format!("discarded {} from {called}", listed(paths))
            }
            Self::AddWorkspace { change } => {
                format!("created a workspace for {called} at {}", cabaret.workspace_add(change, None)?.display())
            }
            Self::RemoveWorkspace { change } => {
                cabaret.workspace_remove(cabaret.workspace_of(change)?.to_ref(), allow)?;
                format!("deleted the workspace of {called}")
            }
            Self::CheckOut { change } => {
                let current = cabaret.workspace_current()?.ok_or("not opened inside a workspace")?;
                cabaret.workspace_switch(current.to_ref(), change, allow)?;
                format!("checked out {called}")
            }
        };
        Ok(report.into())
    }
}

/// Do `action`, passing the safeguards in `allow` should they refuse it.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PerformHere {
    pub action: WorkspaceAction,
    pub allow: BTreeSet<SafeguardKind>,
}

impl Call for PerformHere {
    type Response = Performed;

    fn answer(self, cabaret: &Cabaret) -> Result<Performed> {
        let Self { action, allow } = self;
        performed(action.perform(cabaret, &allow))
    }

    fn wrote(response: &Performed) -> bool { matches!(response, Performed::Done(_)) }
}

/// Create a change titled `title`, passing the safeguards in `allow` should they refuse it.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct Create {
    pub title: String,
    pub place: Place,
    pub allow: BTreeSet<SafeguardKind>,
}

/// [`cabaret_lib::Place`], as the UI gives it.
#[derive(Debug, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Place {
    ChildOf {
        #[ts(as = "BTreeSet<ChangeId>")]
        parents: NEBTreeSet<ChangeId>,
    },
    /// Its parents become those of the new change, which becomes its only one.
    ParentOf { child: ChangeId },
}

impl Call for Create {
    type Response = Performed;

    fn answer(self, cabaret: &Cabaret) -> Result<Performed> {
        let Self { title, place, allow } = self;
        let id = cabaret.generate_id()?;
        let place = match &place {
            Place::ChildOf { parents } => cabaret_lib::Place::ChildOf(parents),
            Place::ParentOf { child } => cabaret_lib::Place::ParentOf(child),
        };
        performed(cabaret.create_placed(&id, &title, place, &cabaret.identity()?, &allow).and_then(|()| {
            let report = format!("created {}", cabaret.called(&id)?);
            Ok(Done { created: Some(id), ..report.into() })
        }))
    }

    fn wrote(response: &Performed) -> bool { matches!(response, Performed::Done(_)) }
}
