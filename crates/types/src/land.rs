use crate::{
    change_id::{ChangeId, ChangeIdRef},
    revision::RevisionId,
};

/// One land of a change into another, as the commit that landed it tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Land {
    pub change: ChangeId,
    /// The commit that landed it.
    pub commit: RevisionId,
    /// The first line of that commit's message: the change's title then, or its id without one.
    pub title: String,
}

/// What asking to land a change came to.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(discriminant = "kind"))]
pub enum Landing {
    /// It landed in `into`.
    Landed { into: ChangeId },
    /// Its forge queued it to land in `into`, and lands it or drops it later; a sync after
    /// either learns of it.
    Queued { into: ChangeId },
}

impl Landing {
    /// This said of `change`, the one asked to land.
    pub fn report(&self, change: &ChangeIdRef) -> String {
        match self {
            Self::Landed { into } => format!("landed {change} into {into}"),
            Self::Queued { into } => format!("queued {change} to land into {into}"),
        }
    }
}

/// The lands a change's history holds, latest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lands {
    pub latest: Vec<Land>,
    /// Whether earlier ones were left out.
    pub earlier: bool,
}

/// A change as it now is, or as one land of it left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeAt<'a> {
    pub change: &'a ChangeIdRef,
    /// The commit that made the land, for the change as that left it; `None` for as it now is.
    pub land: Option<RevisionId>,
}

impl<'a> From<&'a ChangeIdRef> for ChangeAt<'a> {
    fn from(change: &'a ChangeIdRef) -> Self { Self { change, land: None } }
}

impl<'a> From<&'a ChangeId> for ChangeAt<'a> {
    fn from(change: &'a ChangeId) -> Self { Self { change, land: None } }
}
