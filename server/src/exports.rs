//! What syncing has lately written to the forge, for whoever runs the server to keep an eye on.
//! Nothing links to the page, and a restart forgets what it shows; the log has it still.

use std::{
    collections::VecDeque,
    fmt::Write as _,
    sync::{Mutex, MutexGuard},
};

use cabaret_html::markup::{escape, id_link};
use cabaret_lib::{Exported, ForgeChange, ForgeChangeId, ForgeExport, Identity};
use jiff::Timestamp;

use crate::log::log;

/// Where the page is.
pub const PATH: &str = "/exports";

/// How many of the latest exports are kept.
const KEPT: usize = 500;

/// An [`Exported`] of the past.
struct Record {
    at: Timestamp,
    by: Identity,
    export: ForgeExport,
    outcome: Result<ForgeChangeId, String>,
}

/// The latest exports, oldest first.
#[derive(Default)]
pub struct Exports(Mutex<VecDeque<Record>>);

/// A field of a forge change that an export writes.
struct Edit {
    field: &'static str,
    /// What the forge had; `None` in a forge change being opened.
    from: Option<String>,
    to: String,
}

/// What `export` alters.
fn edits(export: &ForgeExport) -> Vec<Edit> {
    let ForgeExport { forge, title, parent, description, .. } = export;
    let forge = forge.as_ref();
    let or_blank = |text: &Option<String>| text.clone().unwrap_or_default();
    let bases = |forge: &ForgeChange| forge.parents.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
    let fields = [
        Edit { field: "title", from: forge.map(|forge| or_blank(&forge.title)), to: title.clone() },
        Edit { field: "base", from: forge.map(bases), to: parent.to_string() },
        Edit { field: "description", from: forge.map(|forge| or_blank(&forge.description)), to: or_blank(description) },
    ];
    fields.into_iter().filter(|edit| edit.from.as_ref() != Some(&edit.to)).collect()
}

/// `export` in a line, but for whose it is and what came of it.
fn line(export: &ForgeExport, number: Option<ForgeChangeId>) -> String {
    let mut line = format!("{} {}", verb(export, number), export.change);
    for Edit { field, from, to } in edits(export) {
        let from = from.map_or_default(|from| format!("{from:?} -> "));
        write!(line, ", {field} {from}{to:?}").expect("writing to a string");
    }
    line
}

/// What `export` does to its change's forge change, `number` where that is known by now.
fn verb(export: &ForgeExport, number: Option<ForgeChangeId>) -> String {
    let (verb, known) = match &export.forge {
        Some(forge) => ("edit", forge.number),
        None => ("open", None),
    };
    number.or(known).map_or_else(|| format!("{verb} for"), |number| format!("{verb} #{number} for"))
}

/// `export` as a page has it, with `before` and `after` around what it does, both HTML.
fn item(before: &str, export: &ForgeExport, number: Option<ForgeChangeId>, after: &str) -> String {
    let edits: String = edits(export)
        .into_iter()
        .map(|Edit { field, from, to }| {
            let from = from.map_or_default(|from| format!("<pre class=\"deleted\">{}</pre>", escape(&from)));
            format!(
                "<div class=\"fact\"><dt>{field}</dt><dd>{from}<pre class=\"added\">{}</pre></dd></div>\n",
                escape(&to)
            )
        })
        .collect();
    let (verb, change) = (verb(export, number), id_link(&export.change));
    format!("<li><p>{before}{verb} {change}{after}</p>\n<dl>\n{edits}</dl></li>\n")
}

fn section(heading: &str, empty: &str, items: &str) -> String {
    match items {
        "" => format!("<h2>{heading}</h2>\n<p class=\"empty\">{empty}</p>\n"),
        items => format!("<h2>{heading}</h2>\n<ul>\n{items}</ul>\n"),
    }
}

impl Exports {
    fn records(&self) -> MutexGuard<'_, VecDeque<Record>> { self.0.lock().expect("no holder panics") }

    /// Log `exported`, and keep it for the page.
    pub fn record(&self, Exported { by, export, outcome }: &Exported<'_>) {
        let outcome = outcome.map_err(|error| format!("{error:?}"));
        let failed = outcome.as_ref().err().map_or_default(|why| format!(" failed: {why}"));
        log(format_args!("export by {by}: {}{failed}", line(export, outcome.as_ref().ok().copied())));
        let mut records = self.records();
        if records.len() == KEPT {
            records.pop_front();
        }
        records.push_back(Record { at: Timestamp::now(), by: by.clone(), export: (*export).clone(), outcome });
    }

    /// The page of them, latest first, under those `pending`: what the next sync would write as
    /// `syncer` were it to export.
    pub fn page(&self, syncer: &Identity, pending: &[ForgeExport]) -> String {
        let pending: String = pending.iter().map(|export| item("", export, None, "")).collect();
        let recent: String = self
            .records()
            .iter()
            .rev()
            .map(|Record { at, by, export, outcome }| {
                let failed = outcome
                    .as_ref()
                    .err()
                    .map_or_default(|why| format!(" <span class=\"blocked\">failed: {}</span>", escape(why)));
                let at = at.strftime("%Y-%m-%d %H:%M:%SZ");
                let after = format!(" by {}{failed}", escape(by.as_ref()));
                item(&format!("<time>{at}</time> "), export, outcome.as_ref().ok().copied(), &after)
            })
            .collect();
        format!(
            "<main class=\"page\">\n<h1>Exports</h1>\n{}{}</main>\n",
            section(&format!("Pending for {}, if exporting", escape(syncer.as_ref())), "nothing", &pending),
            section("Latest since the server started", "none", &recent),
        )
    }
}
