use crate::{change_id::ChangeId, revision::RevisionId};

/// One land of a change into another, as the commit that landed it tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Land {
    pub change: ChangeId,
    /// The commit that landed it.
    pub commit: RevisionId,
    /// The first line of that commit's message: the change's title then, or its id without one.
    pub title: String,
    /// Whether the change's log records the land, so that the change can be read as it left it.
    pub recorded: bool,
}

/// The lands a change's history holds, latest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lands {
    pub latest: Vec<Land>,
    /// Whether earlier ones were left out.
    pub earlier: bool,
}
