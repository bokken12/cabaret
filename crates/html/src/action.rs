//! What pages and an editor's commands can do. On a page each is a form posted to [`PATH`], parsed
//! into a [`Submission`], which writes back the fields it parses from so that a form and its reading
//! cannot drift apart.

use std::{collections::BTreeSet, fmt::Write as _};

use cabaret_lib::{
    Cabaret, ChangeAt, ChangeId, Identity, Landing, Pathspec, Rebase, RepoPath, RepoPaths, Result, Reviewing,
    RevisionId, safeguard::SafeguardKind,
};
use nonempty_collections::NEBTreeSet;
use strum::Display;

use crate::view::View;

/// Where actions are posted.
pub const PATH: &str = "/act";

<<<<<<< banter-lethargic-qsnyrgfe
/// One call into the core about `change`, as whoever submitted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub change: ChangeId,
    pub kind: ActionKind,
}

/// What is done to an [`Action`]'s change, displayed as forms name it.
||||||| base
/// One call into the core about `change`, as whoever submitted it. What frontends share is the
/// core's methods; this names those a form may post, only so that one can be written into a page
/// and read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub change: ChangeId,
    pub kind: ActionKind,
}

/// What is done to an [`Action`]'s change, displayed as forms name it.
=======
/// One call into the core, as whoever submitted it. What frontends share is the core's methods;
/// this names those a form may post, only so that one can be written into a page and read back.
///
/// Displayed as forms name it.
// CR-someday: each is about one change, so this could be a struct of that change and what is done to
// it. That would not fit one about several changes, or about none.
>>>>>>> fantasy-average-0494pdac
#[derive(Debug, Clone, PartialEq, Eq, Display)]
#[strum(serialize_all = "kebab-case")]
<<<<<<< banter-lethargic-qsnyrgfe
#[cfg_attr(feature = "napi", napi_derive::napi(discriminant = "kind", object_to_js = false))]
pub enum ActionKind {
||||||| base
pub enum ActionKind {
=======
pub enum Action {
>>>>>>> fantasy-average-0494pdac
    /// Mark `paths` reviewed up to `tip`, the tip the reader was shown, so that commits arriving
    /// since are left to review: of the change as it now is, or as the land that the commit
    /// `land` made left it.
    Mark {
        change: ChangeId,
        land: Option<RevisionId>,
        tip: RevisionId,
        paths: RepoPaths,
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
    /// Replace its archived parents with their own, and drop those that others are on.
    FixParents {
        change: ChangeId,
    },
    AddOwner {
        change: ChangeId,
        owner: Identity,
    },
    RemoveOwner {
        change: ChangeId,
        owner: Identity,
    },
    /// Create a change titled `title` on `change`.
    CreateChild {
        change: ChangeId,
        title: String,
    },
    /// Create a change titled `title` between `change` and its parents.
    CreateParent {
        change: ChangeId,
        title: String,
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

/// An action as posted: with the safeguards it may pass, and the view to return to once done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    pub action: Action,
    pub allow: BTreeSet<SafeguardKind>,
    pub back: View,
}

/// What an action came to.
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Done {
    /// In a line, for whoever asked.
    pub report: String,
    /// The change it made, to be shown instead of where it was asked from.
    pub created: Option<ChangeId>,
    /// Whether what follows from it may go ahead, rather than wait for conflicts or a queue.
    pub complete: bool,
}

impl Done {
    /// The view to show after, for an action asked from `back`.
    pub fn next(&self, back: &View) -> View { self.created.as_ref().map_or_else(|| back.clone(), |id| View::show(id)) }
}

impl From<String> for Done {
    fn from(report: String) -> Self { Self { report, created: None, complete: true } }
}

impl Action {
<<<<<<< banter-lethargic-qsnyrgfe
    /// What it does, said as a command: "Rebase “Title”".
    pub fn command(&self, cabaret: &Cabaret) -> Result<String> {
        let words = self.kind.to_string().replace('-', " ");
        let (initial, rest) = words.split_at(1);
        // Those of more than a verb act on something of the change's.
        let of = if rest.contains(' ') { " of" } else { "" };
        Ok(format!("{}{rest}{of} {}", initial.to_uppercase(), cabaret.called(&self.change)?))
    }

||||||| base
=======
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
            | Self::CreateChild { change, .. }
            | Self::CreateParent { change, .. }
            | Self::SetTitle { change, .. }
            | Self::SetDescription { change, .. } => change,
        }
    }

>>>>>>> fantasy-average-0494pdac
    pub fn perform(&self, cabaret: &Cabaret, allow: &BTreeSet<SafeguardKind>) -> Result<Done> {
        let words = |words: Vec<String>| words.join(", ");
<<<<<<< banter-lethargic-qsnyrgfe
        let called = cabaret.called(change)?;
        let report = match kind {
            ActionKind::Mark { land, tip, paths } => {
                let pathspecs: Vec<Pathspec> = paths.0.iter().map(Pathspec::literal).collect();
||||||| base
        let called = cabaret.called(change)?;
        let report = match kind {
            ActionKind::Mark { land, tip, paths } => {
                let pathspecs: Vec<Pathspec> = paths.iter().map(Pathspec::literal).collect();
=======
        let called = cabaret.called(self.change())?;
        let report = match self {
            Self::Mark { change, land, tip, paths } => {
                let pathspecs: Vec<Pathspec> = paths.iter().map(Pathspec::literal).collect();
>>>>>>> fantasy-average-0494pdac
                let marked = cabaret.mark(ChangeAt { change, land: *land }, &pathspecs, Some(*tip))?;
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
                Landing::Landed { into } => format!("landed {called} into {}", cabaret.called(&into)?),
                Landing::Queued { into } => {
                    let report = format!("queued {called} to land into {}", cabaret.called(&into)?);
                    return Ok(Done { report, created: None, complete: false });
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
                return Ok(Done { report: done, created: None, complete });
            }
            Self::SetReviewing { change, reviewing } => {
                cabaret.set_reviewing(change, *reviewing, allow)?;
                format!("{called} reviewing: {reviewing}")
            }
            Self::Archive { change } => {
                cabaret.archive(change, allow)?;
                format!("archived {called}")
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
            Self::CreateChild { change, title } => {
                let (id, parents) = (cabaret.generate_id()?, NEBTreeSet::new(change.clone()));
                cabaret.create(&id, title, &parents, &cabaret.identity()?, allow)?;
                let report = format!("created {} with parent {called}", cabaret.called(&id)?);
                return Ok(Done { report, created: Some(id), complete: true });
            }
            Self::CreateParent { change, title } => {
                let id = cabaret.generate_id()?;
                cabaret.create_parent(&id, title, change, &cabaret.identity()?, allow)?;
                let report = format!("created {} as parent of {called}", cabaret.called(&id)?);
                return Ok(Done { report, created: Some(id), complete: true });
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

impl Submission {
    /// The form's fields, in the order [`Self::parse`] may read them back.
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        let Self { action, allow, back } = self;
        let mut fields = vec![("action", action.to_string()), ("change", action.change().to_string())];
        match action {
            Action::Mark { land, tip, paths, .. } => {
                fields.extend(land.map(|land| ("land", land.to_string())));
                fields.push(("tip", tip.to_string()));
                fields.extend(paths.0.iter().map(|path| ("path", path.to_string())));
            }
            Action::AddOwner { owner, .. } | Action::RemoveOwner { owner, .. } => {
                fields.push(("owner", owner.to_string()));
            }
            Action::SetReviewing { reviewing, .. } => fields.push(("reviewing", reviewing.to_string())),
            Action::SetPermanent { permanent, .. } => fields.push(("permanent", permanent.to_string())),
            Action::AddParent { parent, .. } | Action::RemoveParent { parent, .. } => {
                fields.push(("parent", parent.to_string()));
            }
            Action::CreateChild { title, .. } | Action::CreateParent { title, .. } => {
                fields.push(("title", title.clone()));
            }
            Action::SetTitle { title, .. } => fields.push(("title", title.clone().unwrap_or_default())),
            Action::SetDescription { description, .. } => {
                fields.push(("description", description.clone().unwrap_or_default()));
            }
            Action::Endorse { .. }
            | Action::Unendorse { .. }
            | Action::Rebase { .. }
            | Action::FixParents { .. }
            | Action::Land { .. }
            | Action::Archive { .. }
            | Action::Unarchive { .. } => {}
        }
        fields.extend(allow.iter().map(|kind| ("allow", kind.to_string())));
        fields.push(("back", back.href()));
        fields
    }

    /// The submission a posted form's `body` makes; `None` for one no form here would post.
    pub fn parse(body: &str) -> Option<Self> {
        let mut fields: Vec<(String, String)> = form_urlencoded::parse(body.as_bytes()).into_owned().collect();
        // The values of a field, taken so that what is left over is what the action does not know.
        let mut take = |name: &str| -> Vec<String> {
            let (taken, rest) = std::mem::take(&mut fields).into_iter().partition(|(field, _)| field == name);
            fields = rest;
            taken.into_iter().map(|(_, value)| value).collect()
        };
        let one = |values: Vec<String>| -> Option<String> { <[String; 1]>::try_from(values).ok().map(|[value]| value) };
        // A text field left blank clears what it sets.
        let text = |values: Vec<String>| one(values).map(|text| Some(text).filter(|text| !text.trim().is_empty()));
        let name = one(take("action"))?;
        let change: ChangeId = one(take("change"))?.parse().ok()?;
        let action = match name.as_str() {
            "mark" => Action::Mark {
                change,
                land: match take("land") {
                    land if land.is_empty() => None,
                    land => Some(one(land)?.parse().ok()?),
                },
                tip: one(take("tip"))?.parse().ok()?,
                paths: RepoPaths(NEBTreeSet::try_from_set(
                    take("path").iter().map(|path| path.parse().ok()).collect::<Option<BTreeSet<RepoPath>>>()?,
                )?),
            },
            "endorse" => Action::Endorse { change },
            "unendorse" => Action::Unendorse { change },
            "rebase" => Action::Rebase { change },
            "land" => Action::Land { change },
            "set-reviewing" => Action::SetReviewing { change, reviewing: one(take("reviewing"))?.parse().ok()? },
            "archive" => Action::Archive { change },
            "unarchive" => Action::Unarchive { change },
            "set-permanent" => Action::SetPermanent { change, permanent: one(take("permanent"))?.parse().ok()? },
            "add-parent" => Action::AddParent { change, parent: one(take("parent"))?.trim().parse().ok()? },
            "remove-parent" => Action::RemoveParent { change, parent: one(take("parent"))?.parse().ok()? },
            "fix-parents" => Action::FixParents { change },
            "add-owner" => Action::AddOwner { change, owner: one(take("owner"))?.trim().parse().ok()? },
            "remove-owner" => Action::RemoveOwner { change, owner: one(take("owner"))?.parse().ok()? },
            "create-child" => Action::CreateChild { change, title: text(take("title"))?? },
            "create-parent" => Action::CreateParent { change, title: text(take("title"))?? },
            "set-title" => Action::SetTitle { change, title: text(take("title"))? },
            "set-description" => Action::SetDescription { change, description: text(take("description"))? },
            _ => return None,
        };
        let allow = take("allow").iter().map(|kind| kind.parse().ok()).collect::<Option<_>>()?;
        let back = View::from_href(&one(take("back"))?)?;
        fields.is_empty().then_some(Self { action, allow, back })
    }
}
