use gix::{bstr::ByteSlice, diff::blob::InternedInput};

use crate::{
    file_version::FileVersion,
    line_diff::{is_binary, line_diff},
    repo_path::RepoPath,
};

/// How soon a `TODO` asks to be done, as what follows the word says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TodoKind {
    /// A bare `TODO`: within the change that adds it.
    Now,
    /// `TODO-soon`
    Soon,
    /// `TODO-someday`
    Someday,
}

impl TodoKind {
    /// Of the first `TODO` in `line` standing as a word of its own, if any does.
    fn of(line: &[u8]) -> Option<Self> {
        const WORD: &[u8] = b"TODO";
        const SUFFIXES: [(&[u8], TodoKind); 3] =
            [(b"-someday", TodoKind::Someday), (b"-soon", TodoKind::Soon), (b"", TodoKind::Now)];
        let in_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
        line.find_iter(WORD).find_map(|start| {
            if start.checked_sub(1).is_some_and(|index| in_word(&line[index])) {
                return None;
            }
            let rest = &line[start + WORD.len()..];
            SUFFIXES.into_iter().find_map(|(suffix, kind)| {
                let after = rest.strip_prefix(suffix)?.first();
                (!after.is_some_and(|byte| in_word(byte) || *byte == b'-')).then_some(kind)
            })
        })
    }
}

/// A line of a file asking, with a `TODO`, for something to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo {
    pub path: RepoPath,
    /// Counted from one.
    pub line: u32,
    pub kind: TodoKind,
    /// The line, without the whitespace around it.
    pub text: String,
}

impl Todo {
    /// Those on the lines that the diff from `before` to `after` adds to the file at `path`: a
    /// missing side counts as empty, and a binary file has none.
    pub fn added(path: &RepoPath, before: Option<&FileVersion>, after: Option<&FileVersion>) -> Vec<Self> {
        let old = before.map_or_default(|version| version.data.as_slice());
        let new = after.map_or_default(|version| version.data.as_slice());
        if is_binary(old) || is_binary(new) {
            return Vec::new();
        }
        let input = InternedInput::new(old, new);
        line_diff(&input)
            .hunks()
            .flat_map(|hunk| hunk.after)
            .filter_map(|index| {
                let line = input.interner[input.after[index as usize]];
                let kind = TodoKind::of(line)?;
                Some(Self { path: path.clone(), line: index + 1, kind, text: line.trim().to_str_lossy().into_owned() })
            })
            .collect()
    }
}
