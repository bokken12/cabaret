//! What pages and an editor's commands can do. On a page each is a form posted to [`PATH`], parsed
//! into a [`Submission`], which writes back the fields it parses from so that a form and its reading
//! cannot drift apart.

use std::collections::BTreeSet;

pub use cabaret_api::{Action, Done};
use cabaret_lib::{ChangeId, RepoPath, RepoPaths, safeguard::SafeguardKind};
use nonempty_collections::NEBTreeSet;

use crate::view::View;

/// Where actions are posted.
pub const PATH: &str = "/act";

/// An action as posted: with the safeguards it may pass, and the view to return to once done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    pub action: Action,
    pub allow: BTreeSet<SafeguardKind>,
    pub back: View,
}

/// The view to show after an action asked from `back`.
pub fn next(done: &Done, back: &View) -> View {
    done.created.as_ref().map_or_else(|| back.clone(), |id| View::show(id))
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
