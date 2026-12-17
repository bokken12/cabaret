use std::collections::BTreeSet;

use gix::{bstr::ByteSlice, diff::blob::InternedInput};

use crate::{
    file_version::FileVersion,
    identity::Identity,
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

/// Whom a [`Todo`] asks to act.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The owners of the change it is read in: a `TODO`, alone or signed as `TODO(author)`.
    Owners,
    /// Whoever a `TODO(author for them)` names, or the author of a `DONE(author)`, who is to
    /// confirm what was done about it.
    Identity(Identity),
}

const WORD_LEN: usize = 4;
const WORDS: [(&[u8; WORD_LEN], bool); 2] = [(b"TODO", false), (b"DONE", true)];

/// How soon the first `TODO` or `DONE` in `line` asks, who signed it and whom it asks, if any
/// does.
fn parse(line: &[u8]) -> Option<(TodoKind, Option<Identity>, Asked)> {
    WORDS
        .into_iter()
        .flat_map(|(word, done)| {
            line.find_iter(word).filter_map(move |start| Some((start, parse_at(line, start, done)?)))
        })
        .min_by_key(|(start, _)| *start)
        .map(|(_, todo)| todo)
}

/// What the word at `start` asks, if it stands as a word of its own. A `DONE` asks only signed:
/// there is otherwise no one to confirm it.
fn parse_at(line: &[u8], start: usize, done: bool) -> Option<(TodoKind, Option<Identity>, Asked)> {
    const SUFFIXES: [(&[u8], TodoKind); 3] =
        [(b"-someday", TodoKind::Someday), (b"-soon", TodoKind::Soon), (b"", TodoKind::Now)];
    let in_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    if start.checked_sub(1).is_some_and(|index| in_word(&line[index])) {
        return None;
    }
    let rest = &line[start + WORD_LEN..];
    let (rest, kind) = SUFFIXES.into_iter().find_map(|(suffix, kind)| {
        let rest = rest.strip_prefix(suffix)?;
        (!rest.first().is_some_and(|byte| in_word(byte) || *byte == b'-')).then_some((rest, kind))
    })?;
    let names = rest.strip_prefix(b"(").and_then(|rest| rest.split_once_str(")")?.0.to_str().ok());
    let (author, addressee) = match names.and_then(|names| names.split_once(" for ")) {
        Some((author, addressee)) => (Some(author), Some(addressee)),
        None => (names, None),
    };
    let identity = |name: Option<&str>| name?.trim().parse::<Identity>().ok();
    let author = identity(author);
    let asked = match done {
        false => identity(addressee).map_or(Asked::Owners, Asked::Identity),
        true => Asked::Identity(author.clone()?),
    };
    Some((kind, author, asked))
}

/// A line of a file asking, with a `TODO`, for something to be done, or with a `DONE` for what
/// was done about one to be confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo {
    pub path: RepoPath,
    /// Counted from one.
    pub line: u32,
    pub kind: TodoKind,
    /// Who signed it, if anyone.
    pub author: Option<Identity>,
    pub asked: Asked,
    /// The line, without the whitespace around it.
    pub text: String,
}

impl Todo {
    /// Whether this asks `viewer`, as one of the `owners` of the change it is read in or not.
    // TODO-soon(joel): a name that is a role's is to ask each identity the role holds.
    pub fn asks(&self, viewer: &Identity, owners: &BTreeSet<Identity>) -> bool {
        match &self.asked {
            Asked::Owners => owners.contains(viewer),
            Asked::Identity(identity) => identity == viewer,
        }
    }

    /// Whether `viewer` wrote this and waits on another to act on it.
    pub fn awaited_by(&self, viewer: &Identity, owners: &BTreeSet<Identity>) -> bool {
        self.author.as_ref() == Some(viewer) && !self.asks(viewer, owners)
    }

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
                let (kind, author, asked) = parse(line)?;
                let text = line.trim().to_str_lossy().into_owned();
                Some(Self { path: path.clone(), line: index + 1, kind, author, asked, text })
            })
            .collect()
    }
}
