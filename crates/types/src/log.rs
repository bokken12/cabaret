//! The log each change's metadata is stored as: every write commits its own actions behind the
//! change's ref, on the commits it saw, and reading folds them in the order that graph implies.

use std::collections::BTreeSet;

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use strum::{IntoStaticStr, VariantNames};

use crate::{
    ForgeEventId, Reviewing, RevisionId, TimestampS, change_id::ChangeId, error::Result, identity::Identity,
    repo_path::RepoPath,
};

// TODO-someday(joel): move log to its own crate?

/// How a log commit is stored. Logs last as long as their repository, so a format never changes
/// once a Cabaret has written it: storing anything differently takes a new one. Each so far only
/// adds actions to the one before, which earlier Cabarets refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Format {
    V1,
    /// Adds [`LogAction::SetDescription`].
    V2,
    /// Adds [`LogAction::Land`].
    V3,
}

impl Format {
    /// The format of a log commit that names `name`, or none; `None` when this Cabaret knows no
    /// such format, as of one a later Cabaret wrote.
    pub fn named(name: Option<&str>) -> Option<Self> {
        match name {
            None => Some(Self::V1),
            Some("v2") => Some(Self::V2),
            Some("v3") => Some(Self::V3),
            Some(_) => None,
        }
    }

    /// What a commit of this format names it as; `None` for the first, which names none.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::V1 => None,
            Self::V2 => Some("v2"),
            Self::V3 => Some("v3"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, VariantNames, IntoStaticStr)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
#[strum(serialize_all = "kebab-case")]
pub enum LogAction {
    AddOwner {
        owner: Identity,
    },
    AddParent {
        parent: ChangeId,
    },
    Endorse {
        endorser: Identity,
    },
    // TODO-someday(joel): `files: NEBTreeSet<RepoPath>`
    Forget {
        reviewer: Identity,
        file: RepoPath,
    },
    /// That the change landed, taken by the land itself: `revision` is its tip then, `bases` what
    /// that was measured against, and `commit` what landed it in its parent.
    Land {
        revision: RevisionId,
        #[serde(serialize_with = "serialize_bases", deserialize_with = "deserialize_bases")]
        bases: NEBTreeSet<RevisionId>,
        commit: RevisionId,
    },
    Mark {
        reviewer: Identity,
        file: RepoPath,
        revision: RevisionId,
    },
    RemoveOwner {
        owner: Identity,
    },
    RemoveParent {
        parent: ChangeId,
    },
    SetArchived {
        archived: bool,
    },
    /// What a forge change's description was set to, taken only by a forge event. Among
    /// Cabaret's own writers a description is a file merged as text, see `cabaret-transaction`.
    SetDescription {
        description: Option<String>,
    },
    SetPermanent {
        permanent: bool,
    },
    SetReviewing {
        reviewing: Reviewing,
    },
    SetTitle {
        title: Option<String>,
    },
    Unendorse {
        endorser: Identity,
    },
}

fn serialize_bases<S: Serializer>(
    bases: &NEBTreeSet<RevisionId>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_seq(bases)
}

fn deserialize_bases<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<NEBTreeSet<RevisionId>, D::Error> {
    NEBTreeSet::try_from_set(BTreeSet::deserialize(deserializer)?).ok_or_else(|| D::Error::custom("a land has bases"))
}

impl LogAction {
    /// The revision this refers to, which its commit takes as a parent so that it is fetched and
    /// kept for as long as the log is. A land's commit holds all the land refers to.
    pub fn revision(&self) -> Option<RevisionId> {
        match self {
            LogAction::Land { commit, .. } => Some(*commit),
            LogAction::Mark { revision, .. } => Some(*revision),
            _ => None,
        }
    }

    /// The first format that stores this action.
    pub fn since(&self) -> Format {
        match self {
            LogAction::SetDescription { .. } => Format::V2,
            LogAction::Land { .. } => Format::V3,
            _ => Format::V1,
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

/// The actions a log commit of `format` stores as `text`, in the order they were taken.
pub fn parse(format: Format, text: &str) -> Result<Vec<LogAction>> {
    text.lines()
        .map(|line| {
            let action: LogAction = serde_json::from_str(line)?;
            if action.since() > format {
                let name: &str = (&action).into();
                return Err(format!("{format:?} log commits do not store `{name}`").into());
            }
            Ok(action)
        })
        .collect()
}

/// The format [`render`] writes.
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
