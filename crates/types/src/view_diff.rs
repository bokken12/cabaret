use crate::{file_diff::FileDiff, revision::RevisionId};

/// The files a view of a change diffs, as of the change's `tip`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewDiff {
    pub tip: RevisionId,
    pub files: Vec<FileDiff>,
}
