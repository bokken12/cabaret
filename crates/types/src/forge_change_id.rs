use std::fmt;

use serde::{Deserialize, Serialize};

/// The number a forge gives a forge change, which it keeps for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ForgeChangeId(pub u64);

impl fmt::Display for ForgeChangeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
}
