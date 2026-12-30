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

/// One call into the core about `change`, as whoever submitted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub change: ChangeId,
    pub kind: ActionKind,
}

/// What is done to an [`Action`]'s change, displayed as forms name it.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
#[strum(serialize_all = "kebab-case")]
#[cfg_attr(feature = "napi", napi_derive::napi(discriminant = "kind", object_to_js = false))]
pub enum ActionKind {
    /// Mark `paths` reviewed up to `tip`, the tip the reader was shown, so that commits arriving
    /// since are left to review: of the change as it now is, or as the land that the commit
    /// `land` made left it.
    Mark {
        land: Option<RevisionId>,
        tip: RevisionId,
        paths: RepoPaths,
    },
    Endorse,
    Unendorse,
    /// Merge in every parent it lags behind.
    Rebase,
    /// Merge it into its parent, through the forge where origin is on one.
    Land,
    SetReviewing {
        reviewing: Reviewing,
    },
    Archive,
    Unarchive,
    SetPermanent {
        permanent: bool,
    },
    AddParent {
        parent: ChangeId,
    },
    RemoveParent {
        parent: ChangeId,
    },
    /// Replace its archived parents with their own, and drop those that others are on.
    FixParents,
    AddOwner {
        owner: Identity,
    },
    RemoveOwner {
        owner: Identity,
    },
    /// Create a change titled `title` on it.
    CreateChild {
        title: String,
    },
    /// Create a change titled `title` between it and its parents.
    CreateParent {
        title: String,
    },
    SetTitle {
        title: Option<String>,
    },
    SetDescription {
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
    /// What it does, said as a command: "Rebase “Title”".
    pub fn command(&self, cabaret: &Cabaret) -> Result<String> {
        let words = self.kind.to_string().replace('-', " ");
        let (initial, rest) = words.split_at(1);
        // Those of more than a verb act on something of the change's.
        let of = if rest.contains(' ') { " of" } else { "" };
        Ok(format!("{}{rest}{of} {}", initial.to_uppercase(), cabaret.called(&self.change)?))
    }

    pub fn perform(&self, cabaret: &Cabaret, allow: &BTreeSet<SafeguardKind>) -> Result<Done> {
        let Self { change, kind } = self;
        let words = |words: Vec<String>| words.join(", ");
        let called = cabaret.called(change)?;
        let report = match kind {
            ActionKind::Mark { land, tip, paths } => {
                let pathspecs: Vec<Pathspec> = paths.0.iter().map(Pathspec::literal).collect();
                let marked = cabaret.mark(ChangeAt { change, land: *land }, &pathspecs, Some(*tip))?;
                format!("marked {} of {called} reviewed", words(marked.iter().map(ToString::to_string).collect()))
            }
            ActionKind::Endorse => {
                cabaret.endorse(change, allow)?;
                format!("endorsed {called}")
            }
            ActionKind::Unendorse => {
                cabaret.unendorse(change)?;
                format!("withdrew endorsement of {called}")
            }
            ActionKind::Land => match cabaret.land(change, allow)? {
                Landing::Landed { into } => format!("landed {called} into {}", cabaret.called(&into)?),
                Landing::Queued { into } => {
                    let report = format!("queued {called} to land into {}", cabaret.called(&into)?);
                    return Ok(Done { report, created: None, complete: false });
                }
            },
            ActionKind::Rebase => {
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
            ActionKind::SetReviewing { reviewing } => {
                cabaret.set_reviewing(change, *reviewing, allow)?;
                format!("{called} reviewing: {reviewing}")
            }
            ActionKind::Archive => {
                cabaret.archive(change, allow)?;
                format!("archived {called}")
            }
            ActionKind::Unarchive => {
                cabaret.unarchive(change, allow)?;
                format!("unarchived {called}")
            }
            ActionKind::SetPermanent { permanent } => {
                cabaret.set_permanent(change, *permanent, allow)?;
                format!("{called} is {} permanent", if *permanent { "now" } else { "no longer" })
            }
            ActionKind::AddParent { parent } => {
                cabaret.add_parent(change, parent, allow)?;
                format!("added {} as a parent of {called}", cabaret.called(parent)?)
            }
            ActionKind::RemoveParent { parent } => {
                cabaret.remove_parent(change, parent, allow)?;
                format!("removed {} as a parent of {called}", cabaret.called(parent)?)
            }
            ActionKind::FixParents => {
                cabaret.fix_parents(change, allow)?;
                let parents = cabaret.snapshot(&**change)?.parents;
                let parents = parents.iter().map(|parent| cabaret.called(parent)).collect::<Result<_>>()?;
                format!("parents of {called} are now {}", words(parents))
            }
            ActionKind::AddOwner { owner } => {
                cabaret.add_owner(change, owner)?;
                format!("added {owner} as an owner of {called}")
            }
            ActionKind::RemoveOwner { owner } => {
                cabaret.remove_owner(change, owner, allow)?;
                format!("removed {owner} as an owner of {called}")
            }
            ActionKind::CreateChild { title } => {
                let (id, parents) = (cabaret.generate_id()?, NEBTreeSet::new(change.clone()));
                cabaret.create(&id, title, &parents, &cabaret.identity()?, allow)?;
                let report = format!("created {} with parent {called}", cabaret.called(&id)?);
                return Ok(Done { report, created: Some(id), complete: true });
            }
            ActionKind::CreateParent { title } => {
                let id = cabaret.generate_id()?;
                cabaret.create_parent(&id, title, change, &cabaret.identity()?, allow)?;
                let report = format!("created {} as parent of {called}", cabaret.called(&id)?);
                return Ok(Done { report, created: Some(id), complete: true });
            }
            ActionKind::SetTitle { title } => {
                cabaret.set_title(change, title.clone(), allow)?;
                format!("set the title of {called}")
            }
            ActionKind::SetDescription { description } => {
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
        let Self { action: Action { change, kind }, allow, back } = self;
        let mut fields = vec![("action", kind.to_string()), ("change", change.to_string())];
        match kind {
            ActionKind::Mark { land, tip, paths } => {
                fields.extend(land.map(|land| ("land", land.to_string())));
                fields.push(("tip", tip.to_string()));
                fields.extend(paths.0.iter().map(|path| ("path", path.to_string())));
            }
            ActionKind::AddOwner { owner } | ActionKind::RemoveOwner { owner } => {
                fields.push(("owner", owner.to_string()));
            }
            ActionKind::SetReviewing { reviewing } => fields.push(("reviewing", reviewing.to_string())),
            ActionKind::SetPermanent { permanent } => fields.push(("permanent", permanent.to_string())),
            ActionKind::AddParent { parent } | ActionKind::RemoveParent { parent } => {
                fields.push(("parent", parent.to_string()));
            }
            ActionKind::CreateChild { title } | ActionKind::CreateParent { title } => {
                fields.push(("title", title.clone()));
            }
            ActionKind::SetTitle { title } => fields.push(("title", title.clone().unwrap_or_default())),
            ActionKind::SetDescription { description } => {
                fields.push(("description", description.clone().unwrap_or_default()));
            }
            ActionKind::Endorse
            | ActionKind::Unendorse
            | ActionKind::Rebase
            | ActionKind::FixParents
            | ActionKind::Land
            | ActionKind::Archive
            | ActionKind::Unarchive => {}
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
        let kind = match name.as_str() {
            "mark" => ActionKind::Mark {
                land: match take("land") {
                    land if land.is_empty() => None,
                    land => Some(one(land)?.parse().ok()?),
                },
                tip: one(take("tip"))?.parse().ok()?,
                paths: RepoPaths(NEBTreeSet::try_from_set(
                    take("path").iter().map(|path| path.parse().ok()).collect::<Option<BTreeSet<RepoPath>>>()?,
                )?),
            },
            "endorse" => ActionKind::Endorse,
            "unendorse" => ActionKind::Unendorse,
            "rebase" => ActionKind::Rebase,
            "land" => ActionKind::Land,
            "set-reviewing" => ActionKind::SetReviewing { reviewing: one(take("reviewing"))?.parse().ok()? },
            "archive" => ActionKind::Archive,
            "unarchive" => ActionKind::Unarchive,
            "set-permanent" => ActionKind::SetPermanent { permanent: one(take("permanent"))?.parse().ok()? },
            "add-parent" => ActionKind::AddParent { parent: one(take("parent"))?.trim().parse().ok()? },
            "remove-parent" => ActionKind::RemoveParent { parent: one(take("parent"))?.parse().ok()? },
            "fix-parents" => ActionKind::FixParents,
            "add-owner" => ActionKind::AddOwner { owner: one(take("owner"))?.trim().parse().ok()? },
            "remove-owner" => ActionKind::RemoveOwner { owner: one(take("owner"))?.parse().ok()? },
            "create-child" => ActionKind::CreateChild { title: text(take("title"))?? },
            "create-parent" => ActionKind::CreateParent { title: text(take("title"))?? },
            "set-title" => ActionKind::SetTitle { title: text(take("title"))? },
            "set-description" => ActionKind::SetDescription { description: text(take("description"))? },
            _ => return None,
        };
        let allow = take("allow").iter().map(|kind| kind.parse().ok()).collect::<Option<_>>()?;
        let back = View::from_href(&one(take("back"))?)?;
        fields.is_empty().then_some(Self { action: Action { change, kind }, allow, back })
    }
}
