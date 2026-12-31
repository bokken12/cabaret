use crate::{file_diff::FileDiff, revision::RevisionId};

/// The files a view of a change diffs, as of the change's `tip`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewDiff {
    pub tip: RevisionId,
    /// What its workspace had saved, as a commit on `tip`, where that is what is diffed.
    pub saved: Option<RevisionId>,
    pub files: Vec<FileDiff>,
}
