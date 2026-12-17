//! The log each change's metadata is stored as: every write commits its own actions behind the
//! change's ref, on the commits it saw, and reading folds them in the order that graph implies.

use serde::de::DeserializeOwned;

use crate::{ForgeEventId, RevisionId, TimestampS, error::Result, identity::Identity};

// TODO-someday(joel): move log to its own crate?
mod v1;
mod v2;
mod v3;
mod v4;
mod v5;

/// An action as the latest format stores it, which is how everything but reading older formats
/// knows it.
pub use v5::Action as LogAction;

/// How a log commit is stored. Logs last as long as their repository, so a format never changes
/// once a Cabaret has written it: storing anything differently takes a new one, read by
/// converting from the format before, which earlier Cabarets refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    V1,
    V2,
    V3,
    V4,
    V5,
}

impl Format {
    /// The format of a log commit that names `name`, or none; `None` when this Cabaret knows no
    /// such format, as of one a later Cabaret wrote.
    pub fn named(name: Option<&str>) -> Option<Self> {
        match name {
            None => Some(Self::V1),
            Some("v2") => Some(Self::V2),
            Some("v3") => Some(Self::V3),
            Some("v4") => Some(Self::V4),
            Some("v5") => Some(Self::V5),
            Some(_) => None,
        }
    }

    /// What a commit of this format names it as; `None` for the first, which names none.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::V1 => None,
            Self::V2 => Some("v2"),
            Self::V3 => Some("v3"),
            Self::V4 => Some("v4"),
            Self::V5 => Some("v5"),
        }
    }
}

impl LogAction {
    /// The revision this refers to, which its commit takes as a parent so that it is fetched and
    /// kept for as long as the log is. A land's commit holds all the land refers to.
    pub fn revision(&self) -> Option<RevisionId> {
        match self {
<<<<<<< log-forge-review
            LogAction::Land { commit, .. } => Some(*commit),
            LogAction::Mark { revision, .. } | LogAction::MarkAll { revision, .. } => Some(*revision),
||||||| base
            LogAction::Land { commit, .. } => Some(*commit),
            LogAction::Mark { revision, .. } => Some(*revision),
=======
            LogAction::Land { commit, .. } | LogAction::Receive { commit, .. } => Some(*commit),
            LogAction::Mark { revision, .. } => Some(*revision),
>>>>>>> main
            _ => None,
        }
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

/// An action of the fourth format or an earlier one, as the latest stores it.
fn from_v4(action: impl Into<v4::Action>) -> LogAction { LogAction::from(action.into()) }

/// An action of the third format or an earlier one, as the latest stores it.
<<<<<<< log-forge-review
fn from_v3(action: impl Into<v3::Action>) -> LogAction { from_v4(v4::Action::from(action.into())) }
||||||| base
fn from_v3(action: impl Into<v3::Action>) -> LogAction { LogAction::from(action.into()) }
=======
fn from_v3(action: impl Into<v3::Action>) -> LogAction { LogAction::from(v4::Action::from(action.into())) }
>>>>>>> main

/// One value per line of `text`, each a JSON object.
fn lines<T: DeserializeOwned>(text: &str) -> Result<Vec<T>> {
    text.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
}

/// The actions a log commit of `format` stores as `text`, in the order they were taken.
pub fn parse(format: Format, text: &str) -> Result<Vec<LogAction>> {
    match format {
        Format::V1 => Ok(lines::<v1::Action>(text)?.into_iter().map(v2::Action::from).map(from_v3).collect()),
        Format::V2 => Ok(lines::<v2::Action>(text)?.into_iter().map(from_v3).collect()),
<<<<<<< log-forge-review
        Format::V3 => Ok(lines::<v3::Action>(text)?.into_iter().map(from_v3).collect()),
        Format::V4 => Ok(lines::<v4::Action>(text)?.into_iter().map(from_v4).collect()),
        Format::V5 => lines(text),
||||||| base
        Format::V3 => Ok(lines::<v3::Action>(text)?.into_iter().map(LogAction::from).collect()),
        Format::V4 => lines(text),
=======
        Format::V3 => Ok(lines::<v3::Action>(text)?.into_iter().map(from_v3).collect()),
        Format::V4 => Ok(lines::<v4::Action>(text)?.into_iter().map(LogAction::from).collect()),
        Format::V5 => lines(text),
>>>>>>> main
    }
}

/// The format [`render`] writes.
pub const LATEST: Format = Format::V5;

/// `actions` as the latest format stores them: one JSON object per line.
pub fn render(actions: &[LogAction]) -> Result<String> {
    let mut text = String::new();
    for action in actions {
        text.push_str(&serde_json::to_string(action)?);
        text.push('\n');
    }
    Ok(text)
}
