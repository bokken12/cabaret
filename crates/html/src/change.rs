//! The pages of a change: its overview, and the files and lines each of its views diffs.

use std::collections::BTreeSet;

use cabaret_lib::{
<<<<<<< banter-lethargic-qsnyrgfe
    Cabaret, ChangeBody, ChangeId, ChangePage, ChangeSnapshot, ChangedFile, CheckedOut, ConflictMarker, Cr, CrKind,
    DiffView, FileEntry, FileTree, Hunks, Identity, Lands, LeftLanded, LineChange, LineCounts, NamedChange, NextStep,
    Overview, RepoPaths, Result, Reviewing, RevisionId, Route, Standing, name, origin,
||||||| base
    Cabaret, ChangeBody, ChangeId, ChangePage, ChangeSnapshot, ChangedFile, CheckedOut, ConflictMarker, Cr, CrKind,
    DiffView, FileEntry, FileTree, Hunks, Identity, Lands, LeftLanded, LineChange, LineCounts, NamedChange, NextStep,
    Overview, Result, Reviewing, RevisionId, Route, Standing, name, origin,
=======
    Cabaret, ChangeBody, ChangePage, ChangeSnapshot, ChangedFile, CheckedOut, ConflictMarker, Cr, CrKind, DiffView,
    FileEntry, FileTree, Hunks, Identity, Lands, LeftLanded, LineChange, LineCounts, NamedChange, NextStep, Overview,
    Result, Reviewing, RevisionId, Route, Standing, name, origin,
>>>>>>> fantasy-average-0494pdac
};
use nonempty_collections::NEBTreeSet;

use crate::{
    action::{Action, Submission},
    command::{self, Command, Context, Host},
    home::step,
    markup::{self, Choice, Entry, Tab, change_link, escape, id_link},
    view::{Ask, Field, View},
};

/// `page`, with `editing` open to edit where it is shown.
pub fn page(cabaret: &Cabaret, page: &ChangePage, editing: Option<Field>, host: Host) -> Result<String> {
    let mut out = heading(page, editing, host);
    out.push_str(&tabs(page));
    out.push_str(&match &page.body {
        ChangeBody::Overview(overview) => self::overview(cabaret, page, overview, editing, host)?,
        ChangeBody::Files { view, files } => match files.is_empty() {
            true => nothing(*view),
            false => {
                let tree = FileTree::new(files);
                let first = tree.listed_files().first().copied();
                let all = match (host, view) {
                    (Host::Editor, DiffView::Workspace) => {
                        format!("<div class=\"actions\">{}</div>\n", command::button(command::COMMIT_ALL, "Commit all"))
                    }
                    _ => String::new(),
                };
                let selection = command::selection(&on_selected(page, *view, &files[0].0, host));
                format!(
                    "{all}<ul class=\"files\">\n{}</ul>\n{selection}",
                    entries(page, *view, "", &tree.entries(), first, host)
                )
            }
        },
        ChangeBody::Diff { view, files } => match files.is_empty() {
            true => nothing(*view),
            false => diffs(cabaret, page, *view, files)?,
        },
    });
    Ok(out)
}

/// Buttons for what an editor does with the files selected.
fn on_selected(page: &ChangePage, view: DiffView, any: &ChangedFile, host: Host) -> String {
    let open = command::open_selected(host);
    match view {
        DiffView::Review => {
            open + &match host {
                Host::Browser => {
                    // The page's script says which when it is pressed.
                    let mark = marking(page, any);
                    markup::of_files(
                        &submission(mark, View::files(page.at(), view)),
                        "Mark reviewed",
                        command::MARK.key,
                    )
                }
                Host::Editor => command::button(command::MARK, "Mark reviewed"),
            }
        }
        DiffView::Workspace => {
            open + &command::button(command::COMMIT_SELECTED, "Commit")
                + &command::button(command::DISCARD_SELECTED, "Discard")
        }
        DiffView::Diff => open,
    }
}

fn nothing(view: DiffView) -> String { format!("<p class=\"empty\">no {} files</p>\n", view.kind()) }

/// What the change is called, over its id where that differs.
fn heading(page: &ChangePage, editing: Option<Field>, host: Host) -> String {
    let ChangePage { id, land, title, body, .. } = page;
    let called = escape(&name(id, title.as_deref()));
    let overview = matches!(body, ChangeBody::Overview(_));
    let heading = match (overview, land, editing) {
        (true, None, Some(Field::Title)) => {
            let set = Action::SetTitle { change: id.clone(), title: title.clone() };
            markup::editor(&submission(set, View::show(id)), Field::Title, Entry::Line, "Save")
        }
        (true, None, _) => {
            let edit = markup::edit(&View::Edit { change: id.clone(), field: Field::Title }, Field::Title);
            format!("<h1 data-row data-cursor>{called}{edit}</h1>\n")
        }
        _ => format!("<h1>{called}</h1>\n"),
    };
    // On every tab, so that going between them leaves the tabs where they are.
    let create = match (host, land) {
        (_, Some(_)) => None,
        (Host::Browser, None) => Some((
            markup::asking_link(&View::Ask(Ask::CreateChild(id.clone())), "Create child"),
            markup::asking_link(&View::Ask(Ask::CreateParent(id.clone())), "Create parent"),
        )),
        (Host::Editor, None) => {
            let button = match page.view() {
                // Whose keys commit its files.
                Some(DiffView::Workspace) => command::keyless_button,
                _ => command::button,
            };
            Some((button(command::CREATE_CHILD, "Create child"), button(command::CREATE_PARENT, "Create parent")))
        }
    };
    let create = create.map_or_default(|(child, parent)| {
        let create = command::split_button(&child, "Other ways to create", &parent);
        format!("<div class=\"actions\">{create}</div>\n")
    });
    let mut under = String::new();
    if title.as_ref().is_some_and(|title| *title != id.to_string()) || land.is_some() {
        under.push_str(&id_link(id));
    }
    if land.is_some() {
        under.push_str("<span class=\"badge\">as landed</span>");
    }
    if !under.is_empty() {
        under = format!("<p>{under}</p>\n");
    }
    format!("<header class=\"heading\">\n<div>\n{heading}{under}</div>\n{create}</header>\n")
}

fn tabs(page: &ChangePage) -> String {
    let files = |view: DiffView, name, count| Tab {
        view: View::Page(Route::Files { view, change: page.id.clone(), land: page.land }),
        name,
        count,
        showing: page.view() == Some(view),
    };
    let mut tabs = vec![
        Tab {
            view: View::Page(Route::Show { change: page.id.clone(), land: page.land }),
            name: "Overview",
            count: None,
            showing: page.view().is_none(),
        },
        files(DiffView::Diff, "Diff", Some(page.counts.diff)),
        files(DiffView::Review, "Review", Some(page.counts.review)),
    ];
    match page.counts.workspace {
        CheckedOut::Hidden => {}
        CheckedOut::Nowhere => tabs.push(files(DiffView::Workspace, "Workspace", None)),
        CheckedOut::In(count) => tabs.push(files(DiffView::Workspace, "Workspace", Some(count))),
    }
    markup::tabs(&tabs)
}

fn submission(action: Action, back: View) -> Submission { Submission { action, allow: BTreeSet::new(), back } }

/// What to do next, then the change's description beside the facts of it, then its conflicts and
/// the `CR`s it adds, then what landed in it.
fn overview(
    cabaret: &Cabaret,
    page: &ChangePage,
    overview: &Overview,
    editing: Option<Field>,
    host: Host,
) -> Result<String> {
    let Overview { change, now, lands } = overview;
    let next = now.as_ref().map(|standing| next(cabaret, page, change, standing, host));
    let mut out = next.transpose()?.unwrap_or_default();
    let facts = match now {
        Some(standing) => facts(cabaret, page, change, standing, editing, host)?,
        None => facts_as_landed(cabaret, change)?,
    };
    let description = description(page, change, now.is_some(), editing);
    out.push_str(&now.as_ref().map_or_default(left_landed));
    out.push_str(&format!("<div class=\"columns\">\n{description}<dl class=\"facts\">\n{facts}</dl>\n</div>\n"));
    out.push_str(&now.as_ref().map_or_default(|standing| conflicts(page, standing)));
    out.push_str(&now.as_ref().map_or_default(|standing| crs(page, change, standing)));
    out.push_str(&landed(lands));
    Ok(out)
}

/// The next step and what the viewer can do about it, or besides.
fn next(
    cabaret: &Cabaret,
    page: &ChangePage,
    change: &ChangeSnapshot,
    standing: &Standing,
    host: Host,
) -> Result<String> {
    let Standing { viewer, next_step, behind, .. } = standing;
    let id = &page.id;
    let button = |action, label: &str, key| markup::button(&submission(action, View::show(id)), label, key);
    // An editor asks first, and deletes the workspace after.
    let land = |label: &str| match host {
        Host::Editor => command::button(command::LAND, label),
        Host::Browser => button(Action::Land { change: id.clone() }, label, Some("!l")),
    };
    let taking = match next_step {
        Some(NextStep::Land { into }) => Some(land(&format!("Land into {}", cabaret.called(into)?))),
        Some(NextStep::LandAgain { into, .. }) => Some(land(&format!("Land again into {}", cabaret.called(into)?))),
        Some(NextStep::FixParents) => {
            Some(button(Action::FixParents { change: id.clone() }, "Fix parents", Some(command::FIX_PARENTS.key)))
        }
        // Its tab has the key.
        Some(NextStep::Review { reviewers }) if reviewers.contains(viewer) => {
            Some(markup::button_link(&View::files(page.at(), DiffView::Review), "Review", None))
        }
        Some(NextStep::RequestReview) if change.owners.contains(viewer) => {
            let reviewing = change.reviewing.widened().expect("review is requested only while someone is unasked");
            let request = Action::SetReviewing { change: id.clone(), reviewing };
            // The choice of who reviews has the key.
            Some(button(request, "Request review", None))
        }
        _ => None,
    };
    let endorse = (!change.archived && !change.endorsers.contains(viewer))
        .then(|| button(Action::Endorse { change: id.clone() }, "Endorse", Some("!e")));
    let onto = behind.iter().map(|parent| cabaret.called(parent)).collect::<Result<Vec<_>>>()?.join(", ");
    let rebase = (!behind.is_empty())
        .then(|| button(Action::Rebase { change: id.clone() }, &format!("Rebase onto {onto}"), Some("!r")));
    // The one taking the step stands out, and comes first.
    let (primary, others) = match next_step {
        Some(NextStep::Endorse { owners }) if owners.contains(viewer) => (endorse, [rebase, None]),
        Some(NextStep::Rebase { .. }) => (rebase, [endorse, None]),
        _ => (taking, [endorse, rebase]),
    };
    let primary = primary.map_or_default(|button| format!("<span class=\"primary\">{button}</span>"));
    let buttons: String = std::iter::once(primary).chain(others.into_iter().flatten()).collect();
    let what = match next_step {
        Some(next) => format!("<span class=\"label\">Next step</span>{}", step(cabaret, next)?),
        None => "<span class=\"label\">Nothing left to do</span>".to_owned(),
    };
    let broken = match next_step {
        Some(NextStep::FixObligations { broken }) => broken
            .iter()
            .map(|(file, why)| {
                format!("<p class=\"blocked\">{}</p>\n<pre>{}</pre>\n", escape(file.as_ref()), escape(why))
            })
            .collect(),
        _ => String::new(),
    };
    Ok(format!(
        "<section class=\"next\" data-row>\n<p>{what}</p>\n<div class=\"actions\">{buttons}</div>\n{broken}</section>\n"
    ))
}

fn description(page: &ChangePage, change: &ChangeSnapshot, editable: bool, editing: Option<Field>) -> String {
    let id = &page.id;
    if editable && editing == Some(Field::Description) {
        let set = Action::SetDescription { change: id.clone(), description: change.description.clone() };
        let editor = markup::editor(&submission(set, View::show(id)), Field::Description, Entry::Text, "Save");
        return format!("<article class=\"description\">\n{editor}</article>\n");
    }
    let edit = match editable {
        true => markup::edit(&View::Edit { change: id.clone(), field: Field::Description }, Field::Description),
        false => String::new(),
    };
    let text = match &change.description {
        Some(text) => format!("<div class=\"prose\">{}</div>", escape(text)),
        None => "<p class=\"empty\">no description</p>".to_owned(),
    };
    format!("<article class=\"description\" data-row>\n<h2>Description{edit}</h2>\n{text}\n</article>\n")
}

fn revision(id: &RevisionId) -> String {
    let id = id.to_string();
    format!("<code title=\"{id}\">{}</code>", &id[..12])
}

fn revisions<'a>(ids: impl IntoIterator<Item = &'a RevisionId>) -> String {
    or_none(ids.into_iter().map(revision).collect::<Vec<_>>().join(" "))
}

fn or_none(value: String) -> String {
    if value.is_empty() { "<span class=\"empty\">none</span>".to_owned() } else { value }
}

fn people<'a>(people: impl IntoIterator<Item = &'a Identity>) -> String {
    or_none(people.into_iter().map(|person| markup::chip(&escape(person.as_ref()), None)).collect())
}

/// Each fact with the controls that change it.
fn facts(
    cabaret: &Cabaret,
    page: &ChangePage,
    change: &ChangeSnapshot,
    standing: &Standing,
    editing: Option<Field>,
    host: Host,
) -> Result<String> {
    let Standing { viewer, workspace, behind, .. } = standing;
    let id = || page.id.clone();
    let submission = |action| self::submission(action, View::show(&page.id));
    let button = |action, label: &str, key| markup::button(&submission(action), label, key);

    // An editor deletes the workspace too.
    let archiving = |action, label: &str| match host {
        Host::Editor => command::button(command::ARCHIVE, label),
        Host::Browser => button(action, label, Some(command::ARCHIVE.key)),
    };
    let status = match (change.archived, change.permanent) {
        (true, _) => {
            format!(
                "<span class=\"badge\">archived</span>{}",
                archiving(Action::Unarchive { change: id() }, "Unarchive")
            )
        }
        (false, permanent) => {
            let (status, lasting) =
                if permanent { ("permanent", "Make impermanent") } else { ("open", "Make permanent") };
            let archive = archiving(Action::Archive { change: id() }, "Archive");
            let last = button(Action::SetPermanent { change: id(), permanent: !permanent }, lasting, None);
            format!("<span class=\"badge\">{status}</span>{archive}{last}")
        }
    };

    let reviewing = [Reviewing::None, Reviewing::Owners, Reviewing::All].map(|each| {
        let set = submission(Action::SetReviewing { change: id(), reviewing: each });
        (each.to_string(), set, (change.reviewing.widened() == Some(each)).then_some("!v"))
    });

    let mut owners = String::new();
    for owner in &change.owners {
        let remove = submission(Action::RemoveOwner { change: id(), owner: owner.clone() });
        owners.push_str(&markup::chip(&escape(owner.as_ref()), Some((&remove, &format!("Remove {owner}"), None))));
    }
    // The form asks who; the viewer stands in until it is filled in.
    let add = submission(Action::AddOwner { change: id(), owner: viewer.clone() });
    let asked = Entry::Asked { prompt: "email or github:login" };
    owners.push_str(&markup::asking(&add, "owner", asked, "Add owner", "!oa"));

    let mut endorsers = String::new();
    for endorser in &change.endorsers {
        let withdraw = submission(Action::Unendorse { change: id() });
        let own = (endorser == viewer).then_some((&withdraw, "Withdraw endorsement", Some("!e")));
        endorsers.push_str(&markup::chip(&escape(endorser.as_ref()), own));
    }

    let mut parents = String::new();
    for parent in &change.parents {
        let remove = submission(Action::RemoveParent { change: id(), parent: parent.clone() });
        parents.push_str(&markup::chip(
            &change_link(cabaret, parent)?,
            Some((&remove, &format!("Remove {}", cabaret.called(parent)?), None)),
        ));
    }
    parents.push_str(&match (host, editing) {
        (Host::Editor, _) => command::button(command::ADD_PARENT, "Add parent"),
        (Host::Browser, Some(Field::Parent)) => {
            // Those a cycle rules out are left for the core to refuse, with its reason.
            let open = cabaret.open_changes()?.into_iter();
            let candidates: Vec<_> = open
                .filter(|candidate| candidate.id != page.id && !change.parents.contains(&candidate.id))
                .map(|NamedChange { id, title }| Choice { value: id.to_string(), label: name(&id, title.as_deref()) })
                .collect();
            // The form asks which; the change stands in until it is filled in.
            let add = submission(Action::AddParent { change: id(), parent: id() });
            let asked = Entry::Chosen { prompt: "change", choices: &candidates };
            markup::editor(&add, Field::Parent, asked, "Add parent")
        }
        (Host::Browser, _) => markup::add(&View::Edit { change: id(), field: Field::Parent }, "Add parent"),
    });

    let mut bases = revisions(&change.bases);
    if !behind.is_empty() {
        let parents = behind.iter().map(|parent| cabaret.called(parent)).collect::<Result<Vec<_>>>()?.join(", ");
        bases.push_str(&format!(" <span class=\"badge blocked\">behind {}</span>", escape(&parents)));
    }

    let mut out = [
        markup::fact("Status", &status),
        markup::fact("Reviewing", &markup::choice(&change.reviewing.to_string(), &reviewing)),
        markup::fact("Owners", &owners),
        markup::fact("Endorsed by", &or_none(endorsers)),
        markup::fact("Parents", &parents),
        markup::fact("Tip", &revision(&change.tip)),
        markup::fact("Bases", &bases),
    ]
    .concat();
    if let Some(landed) = &change.landed {
        out.push_str(&markup::fact("Landed at", &revision(landed)));
    }
    match workspace {
        CheckedOut::Hidden => {}
        CheckedOut::Nowhere => {
            let create = in_editor(host, &[(command::CREATE_WORKSPACE, "Create")]);
            out.push_str(&markup::fact("Workspace", &(or_none(String::new()) + &create)));
        }
        CheckedOut::In(path) => {
            let path = escape(&path.display().to_string());
            let use_it = in_editor(host, &[(command::GOTO_WORKSPACE, "Open"), (command::DELETE_WORKSPACE, "Delete")]);
            out.push_str(&markup::fact("Workspace", &format!("<code>{path}</code>{use_it}")));
        }
    }
    Ok(out)
}

fn in_editor(host: Host, commands: &[(command::Command, &str)]) -> String {
    match host {
        Host::Browser => String::new(),
        Host::Editor => commands.iter().map(|(command, label)| command::button(*command, label)).collect(),
    }
}

fn facts_as_landed(cabaret: &Cabaret, change: &ChangeSnapshot) -> Result<String> {
    let into = change.parents.iter().map(|parent| Ok(markup::chip(&change_link(cabaret, parent)?, None)));
    let into = into.collect::<Result<String>>()?;
    Ok([
        markup::fact("Landed in", &or_none(into)),
        markup::fact("Landed at", &revisions(&change.landed)),
        markup::fact("Owners", &people(&change.owners)),
        markup::fact("Endorsed by", &people(&change.endorsers)),
        markup::fact("Tip", &revision(&change.tip)),
        markup::fact("Bases", &revisions(&change.bases)),
    ]
    .concat())
}

/// The lands since moved on from that the viewer has files left of, each leading to the change as it
/// left it.
fn left_landed(standing: &Standing) -> String {
    if standing.left_landed.is_empty() {
        return String::new();
    }
    let mut out =
        String::from("<section class=\"landed\">\n<h2>Left to review as landed</h2>\n<ul class=\"stacks\">\n");
    for LeftLanded { land, files } in &standing.left_landed {
        let view = View::Page(Route::Show { change: land.change.clone(), land: Some(land.commit) });
        let noun = if files.get() == 1 { "file" } else { "files" };
        out.push_str(&format!(
            "<li><div class=\"row\" data-row><a class=\"title\" href=\"{}\">{}</a>\
             <span class=\"detail\"><span class=\"badge\">review {files} {noun}</span></span></div></li>\n",
            escape(&view.href()),
            escape(&land.title),
        ));
    }
    out + "</ul>\n</section>\n"
}

/// The conflicts a change holds, each leading to the line opening it.
fn conflicts(page: &ChangePage, Standing { conflicts, .. }: &Standing) -> String {
    if conflicts.is_empty() {
        return String::new();
    }
    let mut out = String::from("<section class=\"landed\">\n<h2>Conflicts</h2>\n<ul class=\"stacks\">\n");
    for ConflictMarker { path, line } in conflicts {
        let view = View::Line { change: page.id.clone(), path: path.clone(), line: *line };
        out.push_str(&format!(
            "<li><div class=\"row\" data-row><a class=\"title\" href=\"{}\">{}:{line}</a></div></li>\n",
            escape(&view.href()),
            escape(path.as_ref()),
        ));
    }
    out + "</ul>\n</section>\n"
}

/// The `CR`s a change adds, each leading to its line.
fn crs(page: &ChangePage, change: &ChangeSnapshot, Standing { viewer, crs, .. }: &Standing) -> String {
    if crs.is_empty() {
        return String::new();
    }
    let mut out = String::from("<section class=\"landed\">\n<h2>CRs</h2>\n<ul class=\"stacks\">\n");
    for cr in crs {
        let Cr { path, line, text, kind, .. } = cr;
        let view = View::Line { change: page.id.clone(), path: path.clone(), line: *line };
        let asks = match kind {
            CrKind::Now if cr.asks(viewer, &change.owners) => "<span class=\"badge\">asks you</span>",
            CrKind::Now => "",
            CrKind::Soon => "<span class=\"badge\">soon</span>",
            CrKind::Someday => "<span class=\"badge\">someday</span>",
        };
        out.push_str(&format!(
            "<li><div class=\"row\" data-row><a class=\"title\" href=\"{}\">{}</a>\
             <span class=\"detail\">{asks}<span class=\"path\">{}:{line}</span></span></div></li>\n",
            escape(&view.href()),
            escape(text),
            escape(path.as_ref()),
        ));
    }
    out + "</ul>\n</section>\n"
}

/// The changes landed in a change, each leading to itself as that land left it.
fn landed(Lands { latest, earlier }: &Lands) -> String {
    if latest.is_empty() {
        return String::new();
    }
    let mut out = String::from("<section class=\"landed\">\n<h2>Landed</h2>\n<ul class=\"stacks\">\n");
    for land in latest {
        let view = View::Page(Route::Show { change: land.change.clone(), land: Some(land.commit) });
        let (href, title) = (escape(&view.href()), escape(&land.title));
        out.push_str(&format!(
            "<li><div class=\"row\" data-row><a class=\"title\" href=\"{href}\">{title}</a></div></li>\n"
        ));
    }
    if *earlier {
        out.push_str("<li class=\"empty\">earlier ones not shown</li>\n");
    }
    out + "</ul>\n</section>\n"
}

/// `entries` of a view's files, those of the folder `within`, the cursor starting on `first` so that diffs can be read
/// in order from the top.
fn entries(
    page: &ChangePage,
    view: DiffView,
    within: &str,
    entries: &[FileEntry<'_>],
    first: Option<&ChangedFile>,
    host: Host,
) -> String {
    let mut out = String::new();
    // Files are to be marked where they are read, so marking them from here is offered less openly.
    let context = match view {
        DiffView::Review => command::context(host, Context::Unreviewed),
        DiffView::Diff | DiffView::Workspace => String::new(),
    };
    // Acting on the row the cursor is on, as pressing them moves it there.
    let commit = match view {
        DiffView::Workspace => {
            in_editor(host, &[(command::COMMIT_SELECTED, "Commit"), (command::DISCARD_SELECTED, "Discard")])
        }
        DiffView::Diff | DiffView::Review => String::new(),
    };
    for entry in entries {
        match entry {
            FileEntry::File { name, file, counts } => {
                let cursor = if first == Some(*file) { " data-cursor" } else { "" };
                let row = file_row(page, view, file, name, *counts);
                out.push_str(&format!(
                    "<li><div class=\"row file\" data-row{cursor}{context}>{row}{commit}</div></li>\n"
                ));
            }
            FileEntry::Folder { name, files: _, counts, entries } => {
                let within = format!("{within}{name}");
                let folder = within.trim_end_matches('/').parse().expect("folders are of paths");
                let href = escape(&View::Folder { change: page.id.clone(), land: page.land, view, folder }.href());
                let counts = counts.map_or_default(self::counts);
                out.push_str(&format!(
                    "<li><details open><summary class=\"row folder\" data-row{context}><a class=\"title\" \
                     href=\"{href}\">{}</a>{counts}{commit}</summary>\n<ul class=\"stack\">\n{}</ul>\n</details></li>\n",
                    escape(name),
                    self::entries(page, view, &within, entries, first, host),
                ));
            }
        }
    }
    out
}

/// A file called `name` leading to its diff, with what happened to it.
fn file_row(page: &ChangePage, view: DiffView, file: &ChangedFile, name: &str, counts: Option<LineCounts>) -> String {
    let (letter, kind) = match file {
        ChangedFile::Added { .. } => ('A', "added"),
        ChangedFile::Deleted { .. } => ('D', "deleted"),
        ChangedFile::Modified { .. } => ('M', "modified"),
        ChangedFile::Renamed { .. } => ('R', "renamed"),
        ChangedFile::Copied { .. } => ('C', "copied"),
    };
    let origin = origin(file).map_or_default(|origin| format!("<span class=\"id\">{}</span>", escape(&origin)));
    format!(
        "<span class=\"kind {kind}\" title=\"{kind}\">{letter}</span><a class=\"title\" href=\"{}\">{}</a>{origin}{}",
        escape(&View::diff(page.at(), view, [file]).href()),
        escape(name),
        counts.map_or_default(self::counts),
    )
}

/// Without zero sides, as they say nothing.
fn counts(counts: LineCounts) -> String {
    let LineCounts::Text { added, removed } = counts else {
        return "<span class=\"counts\">binary</span>".to_owned();
    };
    let side = |count: u32, sign: char, class: &str| match count {
        0 => String::new(),
        _ => format!("<span class=\"{class}\">{sign}{count}</span>"),
    };
    format!("<span class=\"counts\">{}{}</span>", side(added, '+', "added"), side(removed, '-', "deleted"))
}

/// A button marking `file` reviewed up to the tip it is shown at, then leading `back`. Only
/// the review view offers it.
fn mark(page: &ChangePage, view: DiffView, file: &ChangedFile, back: View) -> String {
    let DiffView::Review = view else { return String::new() };
    markup::button(&submission(marking(page, file), back), "Mark reviewed", Some("!m"))
}

<<<<<<< banter-lethargic-qsnyrgfe
fn marking(page: &ChangePage, file: &ChangedFile) -> ActionKind {
    let paths = RepoPaths(NEBTreeSet::new(file.path().clone()));
    ActionKind::Mark { land: page.land, tip: page.tip, paths }
||||||| base
fn marking(page: &ChangePage, file: &ChangedFile) -> ActionKind {
    let paths = NEBTreeSet::new(file.path().clone());
    ActionKind::Mark { land: page.land, tip: page.tip, paths }
=======
fn marking(page: &ChangePage, file: &ChangedFile) -> Action {
    let paths = NEBTreeSet::new(file.path().clone());
    Action::Mark { change: page.id.clone(), land: page.land, tip: page.tip, paths }
>>>>>>> fantasy-average-0494pdac
}

fn diffs(cabaret: &Cabaret, page: &ChangePage, view: DiffView, files: &[(ChangedFile, Hunks)]) -> Result<String> {
    let all = cabaret.view_files(page.at(), view, &[])?;
    // Marking a file leads on to the next left to review, as the editor does, unless they are all here.
    let after = |file: &ChangedFile| {
        let left = if files.len() < all.len() { &all[..] } else { &[] };
        let next = left.iter().position(|listed| listed == file).and_then(|at| left.get(at + 1));
        match next.or_else(|| left.iter().find(|listed| *listed != file)) {
            Some(next) => View::diff(page.at(), view, [next]),
            None => View::files(page.at(), view),
        }
    };
    let mut out = String::new();
    for (index, (file, hunks)) in files.iter().enumerate() {
        let cursor = if index == 0 { " data-cursor" } else { "" };
        let row = file_row(page, view, file, file.path().as_ref(), Some(hunks.counts()));
        let mark = mark(page, view, file, after(file));
        out.push_str(&format!(
            "<details class=\"diff\" open>\n<summary class=\"row file\" data-row{cursor}>{row}{mark}</summary>\n"
        ));
        let Hunks::Text(hunks) = hunks else {
            out.push_str("</details>\n");
            continue;
        };
        for hunk in hunks {
            out.push_str(&format!("<pre class=\"hunk\" data-row><b>{}</b>", escape(&hunk.header)));
            for (change, line) in &hunk.lines {
                let element = match change {
                    LineChange::Context => "span",
                    LineChange::Added => "ins",
                    LineChange::Removed => "del",
                };
                let text = String::from_utf8_lossy(line);
                let ended = text.strip_suffix('\n');
                let unended = if ended.is_none() { "<i>\\ No newline at end of file</i>" } else { "" };
                let text = escape(ended.unwrap_or(&text));
                out.push_str(&format!("<{element}>{}{text}</{element}>{unended}", change.prefix()));
            }
            out.push_str("</pre>\n");
        }
        out.push_str("</details>\n");
    }
    out.push_str(&beside(page, view, &all, files));
    Ok(out)
}

/// The keys to the files before and after those `shown` among `all` that the view has.
fn beside(page: &ChangePage, view: DiffView, all: &[ChangedFile], shown: &[(ChangedFile, Hunks)]) -> String {
    let is_shown = |file: &ChangedFile| shown.iter().any(|(shown, _)| shown == file);
    let (Some(first), Some(last)) = (all.iter().position(is_shown), all.iter().rposition(is_shown)) else {
        return String::new();
    };
    let step = |command: Command, file: Option<&ChangedFile>, edge: &ChangedFile, end: &str| match file {
        Some(file) => markup::button_link(
            &View::diff(page.at(), view, [file]),
            &format!("Go to {}", file.path()),
            Some(command.key),
        ),
        None => command::saying(command, &format!("{} is the {end} file", edge.path())),
    };
    let before = step(command::STEP_UP, first.checked_sub(1).map(|at| &all[at]), &all[first], "first");
    let after = step(command::STEP_DOWN, all.get(last + 1), &all[last], "last");
    format!("<menu hidden>{before}{after}</menu>\n")
}
