use std::fmt;

use serde::Serialize;
use ts_rs::TS;

use crate::change_id::ChangeId;

/// A change with what a sentence calls it: its title, quoted, or its id when it has none.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
pub struct NamedChange {
    pub id: ChangeId,
    pub title: Option<String>,
}

impl fmt::Display for NamedChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.title {
            Some(title) => write!(f, "“{title}”"),
            None => self.id.fmt(f),
        }
    }
}
