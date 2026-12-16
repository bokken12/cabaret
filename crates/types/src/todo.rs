use gix::{bstr::ByteSlice, diff::blob::InternedInput};

use crate::{
    file_version::FileVersion,
    line_diff::{is_binary, line_diff},
    repo_path::RepoPath,
};

/// A line of a file asking, with a `TODO`, for something to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo {
    pub path: RepoPath,
    /// Counted from one.
    pub line: u32,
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
                is_todo(line).then(|| Self {
                    path: path.clone(),
                    line: index + 1,
                    text: line.trim().to_str_lossy().into_owned(),
                })
            })
            .collect()
    }
}

/// Whether `line` holds `TODO` as a word of its own. One put off, as `TODO-someday` is, asks
/// nothing yet.
fn is_todo(line: &[u8]) -> bool {
    const WORD: &[u8] = b"TODO";
    let in_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    line.find_iter(WORD).any(|start| {
        let before = start.checked_sub(1).map(|index| &line[index]);
        let after = line.get(start + WORD.len());
        !before.is_some_and(in_word) && !after.is_some_and(|byte| in_word(byte) || *byte == b'-')
    })
}
