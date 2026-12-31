use serde::Serialize;
use ts_rs::TS;

use crate::repo_path::RepoPath;

/// A line opening a conflict left in a file, as a conflicting merge writes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
pub struct ConflictMarker {
    pub path: RepoPath,
    /// Counted from one.
    pub line: u32,
}
