//! The log each change's metadata is stored as: every write commits its own actions behind the
//! change's ref, on the commits it saw, and reading folds them in the order that graph implies.

use serde::de::DeserializeOwned;

use crate::{ForgeChangeId, ForgeEventId, RevisionId, TimestampS, error::Result, identity::Identity};

// TODO-someday(joel): move log to its own crate?
mod v1;
mod v2;
mod v3;

/// An action as the latest format stores it, which is how everything but reading older formats
/// knows it.
pub use v3::Action as LogAction;

/// How a log commit is stored. Logs last as long as their repository, so a format never changes
/// once a Cabaret has written it: storing anything differently takes a new one, read by
/// converting from the format before, which earlier Cabarets refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    V1,
    V2,
    V3,
}

impl Format {
    /// The format of a log commit that names `name`; `None` when this Cabaret knows no such
    /// format, as of one a later Cabaret wrote.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "v1" => Some(Self::V1),
            "v2" => Some(Self::V2),
            "v3" => Some(Self::V3),
            _ => None,
        }
    }

    /// What a commit of this format names it as.
    pub fn name(self) -> &'static str {
        match self {
            Self::V1 => "v1",
            Self::V2 => "v2",
            Self::V3 => "v3",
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

/// Which forge change an event is of, and where among its events: enough to order those of one
/// second, which is as finely as a forge tells time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventPlace {
    pub forge_change: ForgeChangeId,
    /// How many events of the same second come before it, of those whose order bears on what they do.
    pub nth: u32,
}

/// The forge event a log commit says it records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedEvent {
    pub id: ForgeEventId,
    /// `None` where an earlier format did not say.
    pub place: Option<EventPlace>,
}

/// One event of a forge change's history, as importing it records in the log. Everything here is
/// the forge's own, so that every device importing the event records the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeEvent {
    pub id: ForgeEventId,
    pub place: EventPlace,
    /// Who the forge says caused the event.
    pub author: Identity,
    /// Whether that is an app, as whatever exports for a repository may be, rather than a person.
    /// The log does not hold it: importing weighs it, and records what came of that.
    pub by_app: bool,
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
        Format::V1 => Ok(lines::<v1::Action>(text)?.into_iter().map(v2::Action::from).map(LogAction::from).collect()),
        Format::V2 => Ok(lines::<v2::Action>(text)?.into_iter().map(LogAction::from).collect()),
        Format::V3 => lines(text),
    }
}

/// The forge event a log commit of `format` stores as `text`.
pub fn parse_event(format: Format, text: &str) -> Result<RecordedEvent> {
    match format {
        Format::V1 | Format::V2 => Ok(RecordedEvent { id: text.parse()?, place: None }),
        Format::V3 => Ok(serde_json::from_str::<v3::Event>(text)?.into()),
    }
}

/// The format [`render`] and [`render_event`] write.
pub const LATEST: Format = Format::V3;

/// `actions` as the latest format stores them: one JSON object per line.
pub fn render(actions: &[LogAction]) -> Result<String> {
    let mut text = String::new();
    for action in actions {
        text.push_str(&serde_json::to_string(action)?);
        text.push('\n');
    }
    Ok(text)
}

/// Which event `event` is, as the latest format stores it.
pub fn render_event(event: &ForgeEvent) -> Result<String> {
    Ok(serde_json::to_string(&v3::Event::new(event.id.clone(), event.place))?)
}
