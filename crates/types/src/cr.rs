use std::{collections::BTreeSet, ops::Range};

use gix::{
    bstr::ByteSlice,
    diff::blob::{InternedInput, Token},
};
use serde::{Deserialize, Serialize};

use crate::{
    file_version::FileVersion,
    identity::Identity,
    line_diff::{is_binary, line_diff},
    repo_path::RepoPath,
    roles::{RoleName, Roles},
};

/// How soon a `CR` asks to be done, as what follows the word says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "napi", napi_derive::napi(string_enum = "lowercase"))]
pub enum CrKind {
    /// A bare `CR`: within the change that adds it.
    Now,
    /// `CR-soon`
    Soon,
    /// `CR-someday`
    Someday,
}

/// Whom a [`Cr`] asks to act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Asked {
    /// The owners of the change it is read in: a `CR`, alone or signed as `CR(author)`.
    Owners,
    /// Whoever a `CR(author for them)` names, or the author of an `XCR(author)`, who is to
    /// confirm what was done about it: any one of them, for a role.
    People(BTreeSet<Identity>),
}

/// What opens a comment, leaving out forms ending in another, as `<!--` does.
const OPENERS: [&[u8]; 11] = [b"//", b"//!", b"#", b"--", b";;", b"/*", b"/**", b"/*!", b"(*", b"(**", b"{-"];

/// What a line of a comment or of prose may start with, though code may too.
const BULLETS: [&[u8]; 4] = [b"*", b"-", b";", b"%"];

const WORDS: [(&[u8], bool); 2] = [(b"CR", false), (b"XCR", true)];

/// What a word asks, and the bytes of its line it takes up with its suffix and names.
struct Parsed {
    marker: Range<usize>,
    kind: CrKind,
    author: Option<BTreeSet<Identity>>,
    asked: Asked,
}

/// What the first `CR` or `XCR` in `line` that asks anything asks, if any does.
fn parse(line: &[u8], roles: &Roles) -> Option<Parsed> {
    WORDS
        .into_iter()
        .flat_map(|(word, done)| {
            line.find_iter(word).filter_map(move |start| parse_word(line, start..start + word.len(), done, roles))
        })
        .min_by_key(|parsed| parsed.marker.start)
}

/// Whether what comes `before` a word on its line lets it ask anything, given whether the word is
/// `marked` as asking by what follows it. Code has a `CR` of its own, the carriage return, so one
/// is to come first in a comment, or be marked and come first on an unindented line, as in prose.
fn opens(before: &[u8], marked: bool) -> bool {
    let opener = before.trim_ascii();
    OPENERS.iter().any(|open| opener.ends_with(open)) || (marked && (before.is_empty() || BULLETS.contains(&opener)))
}

/// Whoever `name` names: the people of the role it is among `roles`, or else the identity it is.
fn people(name: &str, roles: &Roles) -> Option<BTreeSet<Identity>> {
    let role = name.parse::<RoleName>().ok().and_then(|role| roles.members(&role).ok());
    role.cloned().or_else(|| Some(BTreeSet::from([name.parse().ok()?])))
}

/// What the `word` of `line` asks, if it stands as a word of its own where one may ask. An `XCR` asks only signed:
/// there is otherwise no one to confirm it.
fn parse_word(line: &[u8], word: Range<usize>, done: bool, roles: &Roles) -> Option<Parsed> {
    const SUFFIXES: [(&[u8], CrKind); 3] =
        [(b"-someday", CrKind::Someday), (b"-soon", CrKind::Soon), (b"", CrKind::Now)];
    let in_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let (before, rest) = (&line[..word.start], &line[word.end..]);
    let (rest, kind) = SUFFIXES.into_iter().find_map(|(suffix, kind)| {
        let rest = rest.strip_prefix(suffix)?;
        (!rest.first().is_some_and(|byte| in_word(byte) || *byte == b'-')).then_some((rest, kind))
    })?;
    if !opens(before, kind != CrKind::Now || rest.starts_with(b":") || rest.starts_with(b"(")) {
        return None;
    }
    let names = rest.strip_prefix(b"(").and_then(|rest| rest.split_once_str(")")?.0.to_str().ok());
    let end = line.len() - rest.len() + names.map_or(0, |names| names.len() + "()".len());
    let (author, addressee) = match names.and_then(|names| names.split_once(" for ")) {
        Some((author, addressee)) => (Some(author), Some(addressee)),
        None => (names, None),
    };
    let whom = |name: Option<&str>| people(name?.trim(), roles);
    let author = whom(author);
    let asked = match done {
        false => whom(addressee).map_or(Asked::Owners, Asked::People),
        true => Asked::People(author.clone()?),
    };
    Some(Parsed { marker: word.start..end, kind, author, asked })
}

/// A line of a file asking, with a `CR`, for something to be done, or with an `XCR` for what
/// was done about one to be confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cr {
    pub path: RepoPath,
    /// Counted from one.
    pub line: u32,
    /// Where on the line the word is, with its suffix and names, counted from zero in the UTF-16
    /// code units editors count in.
    pub marker: Range<u32>,
    pub kind: CrKind,
    /// Whoever it is signed as, if anyone.
    pub author: Option<BTreeSet<Identity>>,
    pub asked: Asked,
    /// The line, without the whitespace around it.
    pub text: String,
}

impl Cr {
    /// Everyone this asks, where `owners` are those of the change it is read in.
    pub fn asked_of<'a>(&'a self, owners: &'a BTreeSet<Identity>) -> &'a BTreeSet<Identity> {
        match &self.asked {
            Asked::Owners => owners,
            Asked::People(people) => people,
        }
    }

    /// Whether this asks `viewer`, as one of the `owners` of the change it is read in or not.
    pub fn asks(&self, viewer: &Identity, owners: &BTreeSet<Identity>) -> bool {
        self.asked_of(owners).contains(viewer)
    }

    /// Whether `viewer` wrote this and waits on another to act on it.
    pub fn awaited_by(&self, viewer: &Identity, owners: &BTreeSet<Identity>) -> bool {
        self.author.as_ref().is_some_and(|author| author.contains(viewer)) && !self.asks(viewer, owners)
    }

    /// Every one in the file at `path` holding `data`, naming people by `roles` or identity; a
    /// binary file has none.
    pub fn all(path: &RepoPath, data: &[u8], roles: &Roles) -> Vec<Self> {
        // Most files hold neither word, which is much quicker to tell of a file whole.
        if data.find(b"CR").is_none() || is_binary(data) {
            return Vec::new();
        }
        (1..).zip(data.lines()).filter_map(|(number, line)| Self::read(path, number, line, roles)).collect()
    }

    /// The one on `line` of the file at `path`, if any, which is its line `number`.
    fn read(path: &RepoPath, number: u32, line: &[u8], roles: &Roles) -> Option<Self> {
        let Parsed { marker, kind, author, asked } = parse(line, roles)?;
        let column = |byte: usize| line[..byte].to_str_lossy().encode_utf16().count().try_into().expect("a line fits");
        let marker = column(marker.start)..column(marker.end);
        let text = line.trim().to_str_lossy().into_owned();
        Some(Self { path: path.clone(), line: number, marker, kind, author, asked, text })
    }

    /// The text of those on the lines that the diff from `before` to `after` removes, and those on
    /// the lines it adds to the file at `path`: a missing side counts as empty, and a binary file
    /// has none.
    pub fn changed(
        path: &RepoPath,
        before: Option<&FileVersion>,
        after: Option<&FileVersion>,
        roles: &Roles,
    ) -> (Vec<String>, Vec<Self>) {
        let old = before.map_or_default(|version| version.data.as_slice());
        let new = after.map_or_default(|version| version.data.as_slice());
        if is_binary(old) || is_binary(new) {
            return (Vec::new(), Vec::new());
        }
        let input = InternedInput::new(old, new);
        let diff = line_diff(&input);
        let read =
            |side: &[Token], index: u32| Self::read(path, index + 1, input.interner[side[index as usize]], roles);
        let removed = diff.hunks().flat_map(|hunk| hunk.before);
        let added = diff.hunks().flat_map(|hunk| hunk.after);
        (
            removed.filter_map(|index| Some(read(&input.before, index)?.text)).collect(),
            added.filter_map(|index| read(&input.after, index)).collect(),
        )
    }
}
