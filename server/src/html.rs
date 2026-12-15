//! Pages as HTML: tags become classes, targets become links, and folds become `<details>`.

use std::{fmt::Write as _, iter::Peekable, ops::Range, slice};

use cabaret_lib::{Fold, Identity, Line, Page, Segment, Tag, Target, ago};

use crate::{sync::Status, view::View};

/// `text` with what HTML would read as markup, in an element or a quoted attribute, written out.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for char in text.chars() {
        match char {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(char),
        }
    }
    out
}

fn class(tag: Tag) -> &'static str {
    match tag {
        Tag::Archived => "archived",
        Tag::Blocked => "blocked",
        Tag::Heading => "heading",
        Tag::ChangeId => "change-id",
        Tag::Revision => "revision",
        Tag::Label => "label",
        Tag::Accent => "accent",
        Tag::Shortcut => "shortcut",
        Tag::Muted => "muted",
        Tag::Added => "added",
        Tag::Deleted => "deleted",
        Tag::Modified => "modified",
        Tag::Renamed => "renamed",
        Tag::Copied => "copied",
    }
}

fn segment(out: &mut String, Segment { text, tag, target }: &Segment, fallback: Option<&Target>) {
    let class = tag.map_or_default(|tag| format!(" class=\"{}\"", class(tag)));
    let text = escape(text);
    match target.as_ref().or(fallback).and_then(View::of) {
        Some(view) => write!(out, "<a{class} href=\"{}\">{text}</a>", escape(&view.href())),
        None if class.is_empty() => write!(out, "{text}"),
        None => write!(out, "<span{class}>{text}</span>"),
    }
    .expect("writing to a string cannot fail");
}

/// A line that leads somewhere is one link. Links do not nest, so where some of its segments
/// lead elsewhere, each of the others leads where the line does instead.
fn line(out: &mut String, element: &str, Line { segments, target }: &Line) {
    let whole = !segments.iter().any(|segment| segment.target.is_some());
    let link = target.as_ref().filter(|_| whole).and_then(View::of);
    write!(out, "<{element} class=\"line\">").expect("writing to a string cannot fail");
    if let Some(view) = &link {
        write!(out, "<a href=\"{}\">", escape(&view.href())).expect("writing to a string cannot fail");
    }
    for each in segments {
        segment(out, each, target.as_ref().filter(|_| !whole));
    }
    if link.is_some() {
        out.push_str("</a>");
    }
    writeln!(out, "</{element}>").expect("writing to a string cannot fail");
}

/// The lines in `rows`, each fold among them as a `<details>` summarized by the line it folds under.
fn lines(out: &mut String, page: &Page, rows: Range<usize>, folds: &mut Peekable<slice::Iter<'_, Fold>>) {
    let row = |fold: u32| usize::try_from(fold).expect("a row fits in memory");
    let mut at = rows.start;
    while at < rows.end {
        // Folds starting on one line fold as the widest of them.
        let mut end = None;
        while let Some(fold) = folds.next_if(|fold| row(fold.start) == at) {
            end = end.max(Some(row(fold.end)));
        }
        match end {
            Some(end) => {
                out.push_str("<details open>\n");
                line(out, "summary", &page.lines[at]);
                lines(out, page, at + 1..end + 1, folds);
                out.push_str("</details>\n");
                at = end + 1;
            }
            None => {
                line(out, "div", &page.lines[at]);
                at += 1;
            }
        }
    }
}

/// `page` as an element of its own.
pub fn page(page: &Page) -> String {
    let mut out = String::from("<main class=\"page\">\n");
    let mut folds = page.folds.iter().peekable();
    lines(&mut out, page, 0..page.lines.len(), &mut folds);
    assert!(folds.next().is_none(), "folds are sorted, and nest or stay disjoint");
    out.push_str("</main>\n");
    out
}

/// A warning for the foot of every page while syncing fails, since all they show is then going
/// stale. When it last went through is the home page's to say, as everywhere Cabaret runs.
fn warning(Status { synced, failing }: &Status) -> String {
    let Some(why) = failing else { return String::new() };
    let synced = match synced {
        Some(at) => format!("last synced with origin {}", ago(at.elapsed())),
        None => "not yet synced with origin".to_owned(),
    };
    format!("<footer class=\"blocked\">sync failing: {} · {synced}</footer>\n", escape(why))
}

/// A whole document holding `body`, which is HTML already, for `viewer`.
pub fn document(title: &str, viewer: &Identity, syncing: &Status, body: &str) -> String {
    format!(
        "<!DOCTYPE html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<title>{title} · Cabaret</title>
<link rel=\"stylesheet\" href=\"/style.css\">
</head>
<body>
<header><a href=\"/\">Cabaret</a> <span class=\"muted\">{viewer}</span></header>
{body}{warning}</body>
</html>
",
        title = escape(title),
        viewer = escape(viewer.as_ref()),
        warning = warning(syncing),
    )
}
