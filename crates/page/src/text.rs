//! Pages drawn as plain text, for a terminal.

use std::{fmt, time::Duration};

use cabaret_types::{
    ChangeAt, ChangeIdRef, ChangeSnapshot, ChangedFile, ConflictMarker, Cr, Lands, LineCounts, RevisionId,
};

use crate::{
    file_tree::FileTree,
    page::{CheckedOut, DiffView, NextStep, Standing, joined},
};

/// Headed by the change's title, then its metadata and next step, with its description last
/// since it may run long. Parents are listed by id, as pointers out should be unique.
pub fn show(id: &ChangeIdRef, change: &ChangeSnapshot, standing: &Standing) -> String {
    let Standing { viewer: _, workspace, next_step, behind, left_landed, conflicts, crs } = standing;
    let status = match (change.archived, change.permanent) {
        (true, _) => "archived",
        (false, true) => "permanent",
        (false, false) => "open",
    };
    let behind = if behind.is_empty() { String::new() } else { format!("  behind {}", joined(behind)) };
    let mut lines = vec![
        name(id, change.title.as_deref()),
        String::new(),
        format!("Id: {id}"),
        format!("Status: {status}"),
        list("Owners", &change.owners),
        list("Endorsed by", &change.endorsers),
        format!("Reviewing: {}", change.reviewing),
        list("Parents", &change.parents),
        format!("Tip: {}", change.tip),
        list("Bases", &change.bases) + &behind,
    ];
    lines.extend(change.landed.map(|landed| format!("Landed at: {landed}")));
    match workspace {
        CheckedOut::Hidden => {}
        CheckedOut::Nowhere => lines.push("Workspace: (none)".to_owned()),
        CheckedOut::In(workspace) => lines.push(format!("Workspace: {}", workspace.display())),
    }
    lines.extend([String::new(), String::new()]);
    lines.push(match next_step {
        None => "Next step: (none)".to_owned(),
        Some(step) => format!("Next step: {step}"),
    });
    if let Some(NextStep::FixObligations { broken }) = next_step {
        for (file, why) in broken {
            lines.extend([String::new(), format!("{file}:")]);
            lines.extend(why.lines().map(str::to_owned));
        }
    }
    lines.extend(left_landed.iter().map(|left| {
        let noun = if left.files.get() == 1 { "file" } else { "files" };
        format!("Left to review: {}{AS_LANDED}  {} {noun}", left.land.title, left.files)
    }));
    lines.push(String::new());
    lines.extend(description(change));
    if !conflicts.is_empty() {
        lines.extend([String::new(), "Conflicts:".to_owned()]);
        lines.extend(conflicts.iter().map(|ConflictMarker { path, line }| format!("{path}:{line}")));
    }
    if !crs.is_empty() {
        lines.extend([String::new(), "CRs:".to_owned()]);
        lines.extend(crs.iter().map(|Cr { path, line, text, .. }| format!("{path}:{line}: {text}")));
    }
    joined_lines(lines)
}

/// `change` as a land left it, which `landed` is and nothing changes: headed by its title
/// then, with who owned and endorsed it, what landed and where, and its description last.
pub fn land(id: &ChangeIdRef, landed: &ChangeSnapshot) -> String {
    let mut lines = vec![
        name(id, landed.title.as_deref()) + AS_LANDED,
        String::new(),
        format!("Id: {id}"),
        list("Landed in", &landed.parents),
        list("Landed at", landed.landed),
        list("Owners", &landed.owners),
        list("Endorsed by", &landed.endorsers),
        format!("Tip: {}", landed.tip),
        list("Bases", &landed.bases),
        String::new(),
    ];
    lines.extend(description(landed));
    joined_lines(lines)
}

/// The changes landed in a change, under a blank line that sets them off from what is said of
/// the change above; empty when none have. A land is named by the title it landed under unless
/// that is only its id.
pub fn landed(landed: &Lands) -> String {
    let mut lines = Vec::new();
    if !landed.latest.is_empty() {
        lines.extend([String::new(), "Landed:".to_owned()]);
    }
    lines.extend(landed.latest.iter().map(|land| {
        let id = land.change.to_string();
        if land.title == id { id } else { format!("{id} {}", land.title) }
    }));
    if landed.earlier {
        lines.push("(earlier ones not shown)".to_owned());
    }
    joined_lines(lines)
}

/// The files `at`'s `view` diffs, headed by the change's name. Files and folders show their line
/// counts where they were counted.
pub fn files<'a>(
    at: impl Into<ChangeAt<'a>>,
    title: Option<&str>,
    view: DiffView,
    files: &[(ChangedFile, Option<LineCounts>)],
) -> String {
    let ChangeAt { change, land } = at.into();
    let kind = view.kind();
    let listed = match files.is_empty() {
        true => format!("no {kind} files\n"),
        false => FileTree::new(files).to_string(),
    };
    format!("{} · {kind} files{}\n\n{listed}", name(change, title), as_landed(land))
}

/// What to do, naming changes by id.
impl fmt::Display for NextStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (text, changes) = self.phrase();
        f.write_str(&text)?;
        if changes.is_empty() { Ok(()) } else { write!(f, " {}", joined(&changes)) }
    }
}

/// `label: a, b` or `label: (none)`.
fn list(label: &str, items: impl IntoIterator<Item: fmt::Display>) -> String {
    let items = joined(items);
    format!("{label}: {}", if items.is_empty() { "(none)" } else { &items })
}

fn description(change: &ChangeSnapshot) -> Vec<String> {
    match &change.description {
        Some(text) => text.lines().map(str::to_owned).collect(),
        None => vec!["(no description)".to_owned()],
    }
}

/// `lines`, each ended by a newline.
fn joined_lines(lines: Vec<String>) -> String { lines.into_iter().map(|line| line + "\n").collect() }

/// What a heading says of a change shown as a land left it.
const AS_LANDED: &str = " · as landed";

fn as_landed(land: Option<RevisionId>) -> &'static str { land.map_or("", |_| AS_LANDED) }

/// What a change is called wherever it is shown: its title, or its id when it has none.
pub fn name(id: &ChangeIdRef, title: Option<&str>) -> String { title.map_or_else(|| id.to_string(), str::to_owned) }

/// `age` in its largest whole unit, up to days.
pub fn ago(age: Duration) -> String {
    const UNITS: [(u64, &str); 3] = [(86400, "day"), (3600, "hour"), (60, "minute")];
    let seconds = age.as_secs();
    match UNITS.into_iter().find(|(unit, _)| seconds >= *unit) {
        Some((unit, name)) => {
            let count = seconds / unit;
            format!("{count} {name}{} ago", if count == 1 { "" } else { "s" })
        }
        None => "just now".to_owned(),
    }
}
