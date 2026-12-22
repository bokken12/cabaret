use serde::{Deserialize, Serialize};

/// The number a forge gives a forge change, which it keeps for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ForgeChangeId(pub u64);
