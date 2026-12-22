use std::collections::BTreeSet;

use gix::{
    bstr::ByteSlice,
    diff::blob::{InternedInput, Token},
};

use crate::{
    file_version::FileVersion,
    identity::Identity,
    line_diff::{is_binary, line_diff},
    repo_path::RepoPath,
};

/// How soon a `CR` asks to be done, as what follows the word says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CrKind {
    /// A bare `CR`: within the change that adds it.
    Now,
    /// `CR-soon`
    Soon,
    /// `CR-someday`
    Someday,
}

/// Whom a [`Cr`] asks to act.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The owners of the change it is read in: a `CR`, alone or signed as `CR(author)`.
    Owners,
    /// Whoever a `CR(author for them)` names, or the author of an `XCR(author)`, who is to
    /// confirm what was done about it.
    Identity(Identity),
}

const WORDS: [(&[u8], bool); 2] = [(b"CR", false), (b"XCR", true)];

/// How soon the first `CR` or `XCR` in `line` asks, who signed it and whom it asks, if any
/// does.
fn parse(line: &[u8]) -> Option<(CrKind, Option<Identity>, Asked)> {
    WORDS
        .into_iter()
        .flat_map(|(word, done)| {
            line.find_iter(word)
                .filter_map(move |start| Some((start, parse_word(&line[..start], &line[start + word.len()..], done)?)))
        })
        .min_by_key(|(start, _)| *start)
        .map(|(_, cr)| cr)
}

/// What the word between `before` and `rest` asks, if it stands as a word of its own. An `XCR`
/// asks only signed: there is otherwise no one to confirm it.
fn parse_word(before: &[u8], rest: &[u8], done: bool) -> Option<(CrKind, Option<Identity>, Asked)> {
    const SUFFIXES: [(&[u8], CrKind); 3] =
        [(b"-someday", CrKind::Someday), (b"-soon", CrKind::Soon), (b"", CrKind::Now)];
    let in_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    if before.last().is_some_and(in_word) {
        return None;
    }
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

/// A line of a file asking, with a `CR`, for something to be done, or with an `XCR` for what
/// was done about one to be confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cr {
    pub path: RepoPath,
    /// Counted from one.
    pub line: u32,
    pub kind: CrKind,
    /// Who signed it, if anyone.
    pub author: Option<Identity>,
    pub asked: Asked,
    /// The line, without the whitespace around it.
    pub text: String,
}

impl Cr {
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

    /// Every one in the file at `path`; a binary file has none.
    pub fn all(path: &RepoPath, file: &FileVersion) -> Vec<Self> { Self::changed(path, None, Some(file)).1 }

    /// The text of those on the lines that the diff from `before` to `after` removes, and those on
    /// the lines it adds to the file at `path`: a missing side counts as empty, and a binary file
    /// has none.
    pub fn changed(
        path: &RepoPath,
        before: Option<&FileVersion>,
        after: Option<&FileVersion>,
    ) -> (Vec<String>, Vec<Self>) {
        let old = before.map_or_default(|version| version.data.as_slice());
        let new = after.map_or_default(|version| version.data.as_slice());
        if is_binary(old) || is_binary(new) {
            return (Vec::new(), Vec::new());
        }
        let input = InternedInput::new(old, new);
        let diff = line_diff(&input);
        let read = |side: &[Token], index: u32| {
            let line = input.interner[side[index as usize]];
            let (kind, author, asked) = parse(line)?;
            let text = line.trim().to_str_lossy().into_owned();
            Some(Self { path: path.clone(), line: index + 1, kind, author, asked, text })
        };
        let removed = diff.hunks().flat_map(|hunk| hunk.before);
        let added = diff.hunks().flat_map(|hunk| hunk.after);
        (
            removed.filter_map(|index| Some(read(&input.before, index)?.text)).collect(),
            added.filter_map(|index| read(&input.after, index)).collect(),
        )
    }
}
