use crate::repo_path::RepoPath;

/// How a language writes comments, as far as a line read alone can tell.
pub struct Comments {
    /// What opens one, leaving out forms ending in another, as `///` does.
    openers: &'static [&'static [u8]],
    /// What a line within one, or of prose, may start with.
    bullets: &'static [&'static [u8]],
    /// Whether an unindented line is as good as a comment.
    prose: bool,
    /// What opens and closes a string.
    quotes: &'static [u8],
}

const C: Comments =
    Comments { openers: &[b"//", b"//!", b"/*", b"/**", b"/*!"], bullets: &[b"*"], prose: false, quotes: b"\"" };
const GO: Comments = Comments { quotes: b"\"`", ..C };
const JAVASCRIPT: Comments = Comments { quotes: b"\"'`", ..C };
const CSS: Comments = Comments { openers: &[b"/*", b"/**", b"/*!"], quotes: b"\"'", ..C };
const HASH: Comments = Comments { openers: &[b"#"], bullets: &[], prose: false, quotes: b"\"'" };
const SQL: Comments = Comments { openers: &[b"--", b"/*"], quotes: b"\"'", ..C };
const OCAML: Comments = Comments { openers: &[b"(*", b"(**"], ..C };
const LISP: Comments = Comments { openers: &[b";"], bullets: &[], prose: false, quotes: b"\"" };
const TEX: Comments = Comments { openers: &[b"%"], bullets: &[], prose: false, quotes: b"" };
const MARKUP: Comments = Comments { openers: &[b"<!--"], bullets: &[], prose: false, quotes: b"" };
const MARKDOWN: Comments = Comments { bullets: &[b"*", b"-"], prose: true, ..MARKUP };

/// Of a language not known: whatever opens a comment in any.
const UNKNOWN: Comments = Comments {
    openers: &[b"//", b"//!", b"#", b"--", b";;", b"/*", b"/**", b"/*!", b"(*", b"(**", b"{-"],
    bullets: &[b"*", b"-", b";", b"%"],
    prose: true,
    quotes: b"",
};

impl Comments {
    /// Those of the language that the suffix of `path` says it is in.
    pub fn of(path: &RepoPath) -> &'static Self {
        let name = path.as_ref().rsplit('/').next().expect("a split has a last part");
        match name.rsplit_once('.').map_or("", |(_, suffix)| suffix) {
            "c" | "h" | "cc" | "hh" | "cpp" | "hpp" | "cxx" | "hxx" | "cu" | "cl" | "m" | "mm" | "rs" | "java"
            | "kt" | "swift" | "scala" | "cs" | "proto" => &C,
            "go" => &GO,
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "qml" => &JAVASCRIPT,
            "css" => &CSS,
            "py" | "pyi" | "sh" | "bash" | "zsh" | "rb" | "yaml" | "yml" | "toml" | "cmake" | "bb" => &HASH,
            "sql" => &SQL,
            "ml" | "mli" => &OCAML,
            "lisp" | "el" | "clj" | "scm" | "sexp" => &LISP,
            "tex" => &TEX,
            "xml" | "svg" => &MARKUP,
            "md" | "markdown" => &MARKDOWN,
            _ => &UNKNOWN,
        }
    }

    /// Whether what is at byte `at` of `line` comes first in a comment, or in a line of one or of prose.
    pub fn open_at(&self, line: &[u8], at: usize) -> bool {
        let before = &line[..at];
        let opener = before.trim_ascii();
        if (self.prose && before.is_empty()) || self.bullets.contains(&opener) {
            return true;
        }
        let end = before.trim_ascii_end().len();
        self.openers.iter().any(|open| opener.ends_with(open) && !self.quoted(line, end - open.len()))
    }

    /// Whether byte `at` of `line` is in a string. One left open by the line's end is not counted, as
    /// its quote may be an apostrophe, or close a string of an earlier line.
    fn quoted(&self, line: &[u8], at: usize) -> bool {
        let mut start = 0;
        while start < at {
            start = match self.string_end(line, start) {
                Some(end) if at < end => return true,
                Some(end) => end,
                None => start + 1,
            };
        }
        false
    }

    /// Past the end of the string that opens at byte `start` of `line`, if one does.
    fn string_end(&self, line: &[u8], start: usize) -> Option<usize> {
        let quote = line[start];
        let (before, rest) = (&line[..start], &line[start + 1..]);
        let apostrophe = quote == b'\'' && before.last().is_some_and(u8::is_ascii_alphanumeric);
        let character = rest.starts_with(b"'") && (before.ends_with(b"'") || before.ends_with(b"'\\"));
        if !self.quotes.contains(&quote) || apostrophe || character {
            return None;
        }
        let mut escaped = false;
        let length = rest.iter().position(|&byte| {
            let closes = byte == quote && !escaped;
            escaped = byte == b'\\' && !escaped;
            closes
        })?;
        Some(start + 1 + length + 1)
    }
}
