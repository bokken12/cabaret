//! What syncing has lately written to the forge, for whoever runs the server to keep an eye on.
//! Nothing links to the page, and a restart forgets what it shows; the log has it still.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
};

use cabaret_html::markup::{escape, id_link};
use cabaret_lib::{Edit, Exported, ForgeChangeId, ForgeExport, HeldExports};
use jiff::Timestamp;

use crate::log::log;

/// Where the page is.
pub const PATH: &str = "/exports";

/// How many of the latest exports are kept.
const KEPT: usize = 500;

/// An [`Exported`] of the past.
struct Record {
    at: Timestamp,
    export: ForgeExport,
    outcome: Result<ForgeChangeId, String>,
}

/// The latest exports, oldest first.
#[derive(Default)]
pub struct Exports(Mutex<VecDeque<Record>>);

/// `export` as a page has it, with `before` and `after` around what it does, both HTML.
fn item(before: &str, export: &ForgeExport, number: Option<ForgeChangeId>, after: &str) -> String {
    let edits: String = export
        .edits()
        .into_iter()
        .map(|Edit { field, from, to }| {
            let from = from.map_or_default(|from| format!("<pre class=\"deleted\">{}</pre>", escape(&from)));
            format!(
                "<div class=\"fact\"><dt>{field}</dt><dd>{from}<pre class=\"added\">{}</pre></dd></div>\n",
                escape(&to)
            )
        })
        .collect();
    let (verb, change) = (export.verb(number), id_link(&export.change));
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
    pub fn record(&self, Exported { export, outcome }: &Exported<'_>) {
        let outcome = outcome.map_err(|error| format!("{error:?}"));
        let came = match &outcome {
            Ok(number) => format!("wrote #{number}"),
            Err(why) => format!("failed: {why}"),
        };
        log(format_args!("export {came}: {export}"));
        let mut records = self.records();
        if records.len() == KEPT {
            records.pop_front();
        }
        records.push_back(Record { at: Timestamp::now(), export: (*export).clone(), outcome });
    }

    /// The page of them, latest first, under those `pending`: what the next sync would write were it
    /// to export, unless they are `held`.
    pub fn page(&self, pending: &[ForgeExport], held: Option<HeldExports>) -> String {
        let held = held.map_or_default(|held| format!("<p class=\"blocked\">{held}</p>\n"));
        let pending: String = pending.iter().map(|export| item("", export, None, "")).collect();
        let recent: String = self
            .records()
            .iter()
            .rev()
            .map(|Record { at, export, outcome }| {
                let failed = outcome
                    .as_ref()
                    .err()
                    .map_or_default(|why| format!(" <span class=\"blocked\">failed: {}</span>", escape(why)));
                let at = at.strftime("%Y-%m-%d %H:%M:%SZ");
                item(&format!("<time>{at}</time> "), export, outcome.as_ref().ok().copied(), &failed)
            })
            .collect();
        format!(
            "<main class=\"page\">\n<h1>Exports</h1>\n{held}{}{}</main>\n",
            section("Pending, if exporting", "nothing", &pending),
            section("Latest since the server started", "none", &recent),
        )
    }
}
