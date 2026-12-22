//! The log each change's metadata is stored as: every write commits its own actions behind the
//! change's ref, on the commits it saw, and reading folds them in the order that graph implies.

use serde::de::DeserializeOwned;

use crate::{ForgeEventId, RevisionId, TimestampS, error::Result, identity::Identity};

// TODO-someday(joel): move log to its own crate?
mod v1;
mod v2;

/// An action as the latest format stores it, which is how everything but reading older formats
/// knows it.
pub use v2::Action as LogAction;

/// How a log commit is stored. Logs last as long as their repository, so a format never changes
/// once a Cabaret has written it: storing anything differently takes a new one, read by
/// converting from the format before, which earlier Cabarets refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    V1,
    V2,
}

impl Format {
    /// The format of a log commit that names `name`; `None` when this Cabaret knows no such
    /// format, as of one a later Cabaret wrote.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "v1" => Some(Self::V1),
            "v2" => Some(Self::V2),
            _ => None,
        }
    }

    /// What a commit of this format names it as.
    pub fn name(self) -> &'static str {
        match self {
            Self::V1 => "v1",
            Self::V2 => "v2",
        }
    }
}

impl LogAction {
    /// The revisions this refers to, which its commit takes as parents so that they are fetched
    /// and kept for as long as the log is. The bases of a land are in the history of its revision.
    pub fn revisions(&self) -> impl Iterator<Item = RevisionId> {
        let (one, other) = match self {
            LogAction::Archive { tip } => (*tip, None),
            // A squash leaves the revision out of what the commit holds.
            LogAction::Land { revision, commit, .. } => (Some(*revision), Some(*commit)),
            LogAction::Mark { revision, .. } | LogAction::MarkAll { revision, .. } => (Some(*revision), None),
            LogAction::Receive { commit, .. } => (Some(*commit), None),
            _ => (None, None),
        };
        one.into_iter().chain(other)
    }
}

/// One event of a forge change's history, as importing it records in the log. Everything here is
/// the forge's own, so that every device importing the event records the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeEvent {
    pub id: ForgeEventId,
    /// Who the forge says caused the event.
    pub author: Identity,
    /// When the forge says it happened.
    pub time: TimestampS,
    /// What the event does to the change.
    pub actions: Vec<LogAction>,
}

/// One value per line of `text`, each a JSON object.
fn lines<T: DeserializeOwned>(text: &str) -> Result<Vec<T>> {
    text.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
}

/// The actions a log commit of `format` stores as `text`, in the order they were taken.
pub fn parse(format: Format, text: &str) -> Result<Vec<LogAction>> {
    match format {
        Format::V1 => Ok(lines::<v1::Action>(text)?.into_iter().map(LogAction::from).collect()),
        Format::V2 => lines(text),
    }
}

/// The format [`render`] writes.
pub const LATEST: Format = Format::V2;

/// `actions` as the latest format stores them: one JSON object per line.
pub fn render(actions: &[LogAction]) -> Result<String> {
    let mut text = String::new();
    for action in actions {
        text.push_str(&serde_json::to_string(action)?);
        text.push('\n');
    }
    Ok(text)
}
