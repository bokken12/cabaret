//! What each view shows and offers to do there, as HTML.

use std::{cell::RefCell, collections::BTreeSet};

use cabaret_lib::{
    Cabaret, ChangeAt, ChangeIdRef, ChangeSnapshot, DiffView, NextStep, Result, Reviewing, Route, Target,
};
use nonempty_collections::NEBTreeSet;

use crate::{
    action::{Action, Submission},
    markup::{self, Entry},
    view::{Field, View},
};

/// The HTML of `view`, as `cabaret` sees it, for a document to hold.
pub fn body(cabaret: &Cabaret, view: &View) -> Result<String> {
    // Read before the page, so that what a form marks reviewed is no newer than what was shown.
    let tip = match view {
        View::Page(Route::Home { .. }) => None,
        View::Page(Route::Show { change, land } | Route::Files { change, land, .. })
        | View::Diff { change, land, .. } => Some(cabaret.snapshot(ChangeAt { change, land: *land })?.tip),
        View::Edit { change, .. } => Some(cabaret.snapshot(change)?.tip),
    };
    let page = match view {
        View::Page(route) => cabaret.page_text(route)?,
        View::Edit { change, .. } => cabaret.page_text(&Route::Show { change: change.clone(), land: None })?,
        View::Diff { change, land, view, paths } => {
            let pathspecs: Vec<_> = paths.iter().map(cabaret_lib::Pathspec::literal).collect();
            cabaret.diff_text(ChangeAt { change, land: *land }, *view, &pathspecs)?
        }
    };
    // Marking one file's diff leads on to the next left to review, as the editor does, and
    // any other marking to the list of what is left.
    let review = match view {
        View::Diff { change, land: None, view: DiffView::Review, paths } if !paths.is_empty() => {
            cabaret.view_files(change, DiffView::Review, &[])?
        }
        View::Page(_) | View::Edit { .. } | View::Diff { .. } => Vec::new(),
    };
    let mark = |target: &Target| -> Option<Submission> {
        // What a land left unreviewed is only read.
        let Target::Diff { view: DiffView::Review, change, land: None, files } = target else { return None };
        let paths = NEBTreeSet::try_from_set(files.iter().map(|file| file.path().clone()).collect())?;
        let after = review.iter().rposition(|file| files.contains(file)).and_then(|at| review.get(at + 1));
        let next = after.or_else(|| review.iter().find(|file| !files.contains(file)));
        Some(Submission {
            action: Action::Mark { change: change.clone(), tip: tip?, paths },
            allow: BTreeSet::new(),
            back: match next {
                Some(next) => View::of(&Target::Diff {
                    view: DiffView::Review,
                    change: change.clone(),
                    land: None,
                    files: vec![next.clone()],
                })?,
                None => View::Page(Route::Files { view: DiffView::Review, change: change.clone(), land: None }),
            },
        })
    };
    // A field is edited from a link beside where it is shown: one for each, on its first line.
    let offered = RefCell::new(Vec::new());
    let edit = |target: &Target| -> Option<String> {
        let (change, field) = Field::of(target)?;
        if offered.borrow().contains(&field) {
            return None;
        }
        offered.borrow_mut().push(field);
        Some(markup::edit(&View::Edit { change: change.clone(), field }))
    };
    // A change behind its parents is brought up to date from where its bases say so.
    let rebase = |target: &Target| -> Result<Option<String>> {
        let Target::Bases { change } = target else { return Ok(None) };
        let behind = cabaret.behind(change)?;
        if behind.is_empty() {
            return Ok(None);
        }
        let onto = behind.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let back = View::Page(Route::Show { change: change.clone(), land: None });
        let rebase = Submission { action: Action::Rebase { change: change.clone() }, allow: BTreeSet::new(), back };
        Ok(Some(markup::button(&rebase, &format!("Rebase onto {onto}"), Some("!r"))))
    };
    let mut rebases = Vec::new();
    for target in page.lines.iter().filter_map(|line| line.target.as_ref()) {
        rebases.extend(rebase(target)?.map(|button| (target.clone(), button)));
    }
    let controls = |target: &Target| match (mark(target), rebases.iter().find(|(behind, _)| behind == target)) {
        (Some(mark), _) => markup::button(&mark, "mark reviewed", Some("!m")),
        (None, Some((_, rebase))) => rebase.clone(),
        (None, None) => edit(target).unwrap_or_default(),
    };
    // The field being edited is a form where its lines stood: the first of them, the rest gone.
    let editor = match view {
        View::Edit { change, field } => Some((*field, RefCell::new(Some(editor(cabaret, change, *field)?)))),
        View::Page(_) | View::Diff { .. } => None,
    };
    // What a change's page shows of it is changed where it stands.
    let metadata = match view {
        View::Page(Route::Show { change, land: None }) | View::Edit { change, .. } => {
            let back = View::Page(Route::Show { change: change.clone(), land: None });
            let mut lines = Vec::new();
            for target in page.lines.iter().filter_map(|line| line.target.as_ref()) {
                lines.extend(
                    metadata_controls(cabaret, change, target, &back)?.map(|controls| (target.clone(), controls)),
                );
            }
            lines
        }
        View::Page(_) | View::Diff { .. } => Vec::new(),
    };
    let replacing = |target: &Target| -> Option<String> {
        if let Some((_, controls)) = metadata.iter().find(|(changed, _)| changed == target) {
            return Some(controls.clone());
        }
        let (editing, form) = editor.as_ref()?;
        let (_, field) = Field::of(target)?;
        (field == *editing).then(|| form.borrow_mut().take().unwrap_or_default())
    };
    let mut body = markup::page(&page, &controls, &replacing);
    if let View::Page(Route::Show { change, land: None }) = view {
        body.push_str(&change_actions(cabaret, change, view)?);
    }
    Ok(body)
}

/// A form setting `field` of `change` from what it holds now, returning to the change's page.
fn editor(cabaret: &Cabaret, change: &ChangeIdRef, field: Field) -> Result<String> {
    let ChangeSnapshot { title, description, .. } = cabaret.snapshot(change)?;
    let change = change.to_owned();
    let (action, entry) = match field {
        Field::Title => (Action::SetTitle { change: change.clone(), title }, Entry::Line),
        Field::Description => (Action::SetDescription { change: change.clone(), description }, Entry::Text),
    };
    let back = View::Page(Route::Show { change, land: None });
    Ok(markup::editor(&Submission { action, allow: BTreeSet::new(), back }, field.name(), entry))
}

/// The line of `change`'s page that `target` leads from, as the controls that change what it
/// shows; each returns to `back`.
fn metadata_controls(cabaret: &Cabaret, change: &ChangeIdRef, target: &Target, back: &View) -> Result<Option<String>> {
    let ChangeSnapshot { owners, endorsers, reviewing, parents, archived, permanent, .. } = cabaret.snapshot(change)?;
    let viewer = cabaret.identity()?;
    let change = || change.to_owned();
    let submission = |action| Submission { action, allow: BTreeSet::new(), back: back.clone() };
    let button = |action, label: &str, key| markup::button(&submission(action), label, key);
    Ok(Some(match target {
        Target::Status { .. } if archived => {
            let unarchive = button(Action::Unarchive { change: change() }, "Unarchive", None);
            markup::field("Status:", &format!("archived {unarchive}"))
        }
        Target::Status { .. } => {
            let (status, lasting) = match permanent {
                true => ("permanent", "Make impermanent"),
                false => ("open", "Make permanent"),
            };
            let archive = button(Action::Archive { change: change() }, "Archive", None);
            let last = button(Action::SetPermanent { change: change(), permanent: !permanent }, lasting, None);
            markup::field("Status:", &format!("{status} {archive}{last}"))
        }
        Target::Owners { .. } => {
            let mut controls: String = owners
                .iter()
                .map(|owner| {
                    let remove = submission(Action::RemoveOwner { change: change(), owner: owner.clone() });
                    markup::chip(&markup::escape(owner.as_ref()), Some((&remove, &format!("Remove {owner}"))))
                })
                .collect();
            // The form asks who; the viewer stands in until it is filled in.
            let add = submission(Action::AddOwner { change: change(), owner: viewer });
            let asked = Entry::Asked { prompt: "add an owner", suggestions: &[] };
            controls.push_str(&markup::asking(&add, "owner", asked, "Add owner", "!o"));
            markup::field("Owners:", &controls)
        }
        Target::Endorsers { .. } => {
            let mut controls: String = endorsers
                .iter()
                .map(|endorser| {
                    let withdraw = submission(Action::Unendorse { change: change() });
                    let shown = markup::escape(endorser.as_ref());
                    markup::chip(&shown, (*endorser == viewer).then_some((&withdraw, "Withdraw endorsement")))
                })
                .collect();
            if !endorsers.contains(&viewer) {
                controls.push_str(&button(Action::Endorse { change: change() }, "Endorse", Some("!e")));
            }
            markup::field("Endorsed by:", &controls)
        }
        Target::Reviewing { .. } => {
            let options = [Reviewing::None, Reviewing::Owners, Reviewing::All].map(|each| {
                let set = submission(Action::SetReviewing { change: change(), reviewing: each });
                (each.to_string(), set, (reviewing.widened() == Some(each)).then_some("!v"))
            });
            markup::field("Reviewing:", &markup::choice(&reviewing.to_string(), &options))
        }
        Target::Parents { .. } => {
            let mut controls: String = parents
                .iter()
                .map(|parent| {
                    let remove = submission(Action::RemoveParent { change: change(), parent: parent.clone() });
                    let shown = markup::link(
                        &View::Page(Route::Show { change: parent.clone(), land: None }),
                        &parent.to_string(),
                    );
                    markup::chip(&shown, Some((&remove, &format!("Remove {parent}"))))
                })
                .collect();
            // Those a cycle rules out are left for the core to refuse, with its reason.
            let mut candidates = Vec::new();
            for candidate in cabaret.changes()? {
                let open = !cabaret.snapshot(&candidate)?.archived;
                if open && candidate != change() && !parents.contains(&candidate) {
                    candidates.push(candidate.to_string());
                }
            }
            // The form asks which; the change stands in until it is filled in.
            let add = submission(Action::AddParent { change: change(), parent: change() });
            let asked = Entry::Asked { prompt: "add a parent", suggestions: &candidates };
            controls.push_str(&markup::asking(&add, "parent", asked, "Add parent", "!p"));
            markup::field("Parents:", &controls)
        }
        _ => return Ok(None),
    }))
}

/// What can be done to `change` as a whole, each returning to `back`.
fn change_actions(cabaret: &Cabaret, change: &ChangeIdRef, back: &View) -> Result<String> {
    let submission = |action| Submission { action, allow: BTreeSet::new(), back: back.clone() };
    let change = || change.to_owned();
    let mut out = String::from("<section class=\"actions\">\n");
    match cabaret.next_step(&change())? {
        Some(NextStep::Land { into }) => {
            let land = submission(Action::Land { change: change() });
            out.push_str(&markup::button(&land, &format!("Land into {into}"), Some("!l")));
        }
        Some(NextStep::LandAgain { into, .. }) => {
            let land = submission(Action::Land { change: change() });
            out.push_str(&markup::button(&land, &format!("Land again into {into}"), Some("!l")));
        }
        _ => {}
    }
    out.push_str("\n</section>\n");
    Ok(out)
}
