//! What syncing has lately written to the forge, for whoever runs the server to keep an eye on.
//! Nothing links to the page, which is text, and a restart forgets what it shows; the log has it still.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
};

use cabaret_lib::{Exported, ForgeChangeId, ForgeExport, ago};
use jiff::Timestamp;

use crate::{log::log, sync::Status};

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

fn section(heading: &str, lines: impl Iterator<Item = String>) -> String {
    let lines: Vec<String> = lines.map(|line| format!("  {line}\n")).collect();
    let lines = if lines.is_empty() { "  none\n".to_owned() } else { lines.concat() };
    format!("{heading}:\n{lines}")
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

    /// The page of them, latest first, under how syncing stands and those `pending`: what the next
    /// sync would write were it to export.
    pub fn page(&self, Status { synced, failing }: &Status, pending: &[ForgeExport]) -> String {
        let synced = synced.map_or_else(|| "never".to_owned(), |at| ago(at.elapsed()));
        let failing = failing.as_ref().map_or_default(|why| format!("Failing: {why}\n"));
        let records = self.records();
        let latest = records.iter().rev().map(|Record { at, export, outcome }| {
            let outcome = match outcome {
                Ok(number) => format!("wrote #{number}"),
                Err(why) => format!("failed: {why}"),
            };
            format!("{} {outcome}: {export}", at.strftime("%Y-%m-%d %H:%M:%SZ"))
        });
        format!(
            "Synced: {synced}\n{failing}\n{}\n{}",
            section("Pending, if exporting", pending.iter().map(ToString::to_string)),
            section("Latest since the server started", latest),
        )
    }
}
