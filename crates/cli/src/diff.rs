//! Diffs as `git diff` shows them, so that people, agents and git tools alike can read them.

use cabaret_lib::{
    ChangedFile, FileVersion, Hunk, Hunks,
    gix::bstr::{BString, ByteVec},
};

/// `file`'s diff from `before` to `after`, with fixed options so that every clone renders it alike.
pub fn unified(file: &ChangedFile, before: Option<&FileVersion>, after: Option<&FileVersion>) -> BString {
    let (from, path) = (file.source(), file.path());
    let mut diff = BString::from(format!("diff --git a/{from} b/{path}\n"));
    match (before, after) {
        (None, Some(after)) => diff.push_str(format!("new file mode {:o}\n", after.mode)),
        (Some(before), None) => diff.push_str(format!("deleted file mode {:o}\n", before.mode)),
        (Some(before), Some(after)) if before.mode != after.mode => {
            diff.push_str(format!("old mode {:o}\nnew mode {:o}\n", before.mode, after.mode));
        }
        _ => {}
    }
    match file {
        ChangedFile::Renamed { .. } => diff.push_str(format!("rename from {from}\nrename to {path}\n")),
        ChangedFile::Copied { .. } => diff.push_str(format!("copy from {from}\ncopy to {path}\n")),
        ChangedFile::Added { .. } | ChangedFile::Deleted { .. } | ChangedFile::Modified { .. } => {}
    }

    let a = before.map_or_else(|| "/dev/null".to_owned(), |_| format!("a/{from}"));
    let b = after.map_or_else(|| "/dev/null".to_owned(), |_| format!("b/{path}"));
    let empty = BString::default();
    let old = before.map_or(&empty, |before| &before.data);
    let new = after.map_or(&empty, |after| &after.data);
    if old == new {
        return diff;
    }
    let hunks = match Hunks::new(before, after) {
        Hunks::Binary => {
            diff.push_str(format!("Binary files {a} and {b} differ\n"));
            return diff;
        }
        Hunks::Text(hunks) => hunks,
    };
    diff.push_str(format!("--- {a}\n+++ {b}\n"));
    for Hunk { header, lines } in hunks {
        diff.push_str(format!("{header}\n"));
        for (change, line) in lines {
            diff.push_char(change.prefix());
            diff.extend_from_slice(&line);
            // As git marks a line its file ends without ending.
            if !line.ends_with(b"\n") {
                diff.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    diff
}
