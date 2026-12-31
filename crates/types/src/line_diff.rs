use gix::{
    bstr::{BString, ByteVec},
    diff::blob::{
        Algorithm, Diff, InternedInput, UnifiedDiff, diff_with_slider_heuristics,
        unified_diff::{ConsumeHunk, ContextSize, DiffLineKind, HunkHeader},
    },
};
use serde::Serialize;
use ts_rs::TS;

use crate::file_version::FileVersion;

/// The lines a file's diff adds and removes, counted as its unified diff shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LineCounts {
    Binary,
    Text { added: u32, removed: u32 },
}

impl LineCounts {
    /// Between the sides a file is on: a missing side counts as empty.
    pub fn new(before: Option<&FileVersion>, after: Option<&FileVersion>) -> Self {
        let old = before.map_or_default(|version| version.data.as_slice());
        let new = after.map_or_default(|version| version.data.as_slice());
        if is_binary(old) || is_binary(new) {
            return Self::Binary;
        }
        let diff = line_diff(&InternedInput::new(old, new));
        Self::Text { added: diff.count_additions(), removed: diff.count_removals() }
    }
}

/// As git decides, by a NUL byte early on.
pub fn is_binary(data: &[u8]) -> bool { data[..data.len().min(8000)].contains(&0) }

/// With fixed options, so that every clone diffs alike.
pub fn line_diff(input: &InternedInput<&[u8]>) -> Diff { diff_with_slider_heuristics(Algorithm::Histogram, input) }

/// What a diff says of one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineChange {
    Context,
    Added,
    Removed,
}

impl LineChange {
    /// What a unified diff starts the line with.
    pub fn prefix(self) -> char {
        match self {
            Self::Context => ' ',
            Self::Added => '+',
            Self::Removed => '-',
        }
    }
}

/// A run of a file's lines that differ, with those around them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// Where it lies on each side, as `@@ -2,7 +2,7 @@`.
    pub header: String,
    /// Each line as its file has it, with the newline ending it unless the file ends without one.
    pub lines: Vec<(LineChange, BString)>,
}

impl Hunk {
    /// As a unified diff has it.
    pub fn unified(&self) -> BString {
        let mut text = BString::from(format!("{}\n", self.header));
        for (change, line) in &self.lines {
            text.push_char(change.prefix());
            text.extend_from_slice(line);
            // As git marks a line its file ends without ending.
            if !line.ends_with(b"\n") {
                text.push_str("\n\\ No newline at end of file\n");
            }
        }
        text
    }
}

/// How a file's sides differ, as a unified diff shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hunks {
    Binary,
    /// Empty when the sides hold the same lines.
    Text(Vec<Hunk>),
}

impl Hunks {
    /// Between the sides a file is on: a missing side counts as empty.
    pub fn new(before: Option<&FileVersion>, after: Option<&FileVersion>) -> Self {
        let old = before.map_or_default(|version| version.data.as_slice());
        let new = after.map_or_default(|version| version.data.as_slice());
        if is_binary(old) || is_binary(new) {
            return Self::Binary;
        }
        let input = InternedInput::new(old, new);
        let diff = line_diff(&input);
        let hunks = UnifiedDiff::new(&diff, &input, Collect::default(), ContextSize::symmetrical(3));
        Self::Text(hunks.consume().expect("collecting hunks in memory cannot fail"))
    }

    /// The lines added, as text; none for a binary file.
    pub fn added(&self) -> String {
        let Self::Text(hunks) = self else { return String::new() };
        let added = hunks.iter().flat_map(|hunk| &hunk.lines).filter(|(change, _)| *change == LineChange::Added);
        added.map(|(_, line)| line.to_string()).collect()
    }

    pub fn counts(&self) -> LineCounts {
        let Self::Text(hunks) = self else { return LineCounts::Binary };
        let count = |change| {
            let lines = hunks.iter().flat_map(|hunk| &hunk.lines).filter(|(of, _)| *of == change).count();
            u32::try_from(lines).expect("a file has fewer lines than bytes")
        };
        LineCounts::Text { added: count(LineChange::Added), removed: count(LineChange::Removed) }
    }
}

#[derive(Default)]
struct Collect(Vec<Hunk>);

impl ConsumeHunk for Collect {
    type Out = Vec<Hunk>;

    fn consume_hunk(&mut self, header: HunkHeader, lines: &[(DiffLineKind, &[u8])]) -> std::io::Result<()> {
        let change = |kind| match kind {
            DiffLineKind::Context => LineChange::Context,
            DiffLineKind::Add => LineChange::Added,
            DiffLineKind::Remove => LineChange::Removed,
        };
        let lines = lines.iter().map(|&(kind, line)| (change(kind), line.into())).collect();
        self.0.push(Hunk { header: header.to_string(), lines });
        Ok(())
    }

    fn finish(self) -> Vec<Hunk> { self.0 }
}
