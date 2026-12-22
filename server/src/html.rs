//! Pages as HTML: tags become classes, targets become links, folds become `<details>`, and the
//! lines drawing tabs become a `<nav>` of them.

use std::{fmt::Write as _, iter::Peekable, ops::Range, slice};

use cabaret_lib::{Fold, Identity, Line, Segment, Tab, Tag, Target, Text, ago};

use crate::{
    action::{self, Submission},
    sync::Status,
    view::View,
};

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
        Some(view) => {
            let key = view.key().map_or_default(|key| format!(" data-key=\"{key}\""));
            write!(out, "<a{class}{key} href=\"{}\">{text}</a>", escape(&view.href()))
        }
        None if class.is_empty() => write!(out, "{text}"),
        None => write!(out, "<span{class}>{text}</span>"),
    }
    .expect("writing to a string cannot fail");
}

/// Tabs as links, in place of the lines drawing them as text.
fn tabs(out: &mut String, tabs: &[Tab]) {
    out.push_str("<nav class=\"tabs\">");
    for Tab { text, showing, muted, target } in tabs {
        let view = View::of(target).expect("a tab leads to a page");
        let class = match (showing, muted) {
            (true, _) => " class=\"showing\" aria-current=\"page\"",
            (false, true) => " class=\"muted\"",
            (false, false) => "",
        };
        let key = view.key().map_or_default(|key| format!(" data-key=\"{key}\""));
        write!(out, "<a{class}{key} href=\"{}\">{}</a>", escape(&view.href()), escape(text))
            .expect("writing to a string cannot fail");
    }
    out.push_str("</nav>\n");
}

/// What a line that leads to `target` offers to do there, as HTML placed after it.
pub type Controls<'a> = &'a dyn Fn(&Target) -> String;

/// The HTML to stand in place of a line that leads to `target`; empty takes the line away.
pub type Replacing<'a> = &'a dyn Fn(&Target) -> Option<String>;

/// A line that leads somewhere is one link. Links do not nest, so where some of its segments
/// lead elsewhere, each of the others leads where the line does instead.
fn line(out: &mut String, element: &str, Line { segments, target }: &Line, cursor: bool, controls: Controls<'_>) {
    let whole = !segments.iter().any(|segment| segment.target.is_some());
    let link = target.as_ref().filter(|_| whole).and_then(View::of);
    let cursor = if cursor { " data-cursor" } else { "" };
    // Prose, which wraps where the rest of a page is laid out by column.
    let class = match target {
        Some(Target::Description { .. }) => "line prose",
        _ => "line",
    };
    write!(out, "<{element} class=\"{class}\"{cursor}>").expect("writing to a string cannot fail");
    if let Some(view) = &link {
        write!(out, "<a href=\"{}\">", escape(&view.href())).expect("writing to a string cannot fail");
    }
    for each in segments {
        segment(out, each, target.as_ref().filter(|_| !whole));
    }
    if link.is_some() {
        out.push_str("</a>");
    }
    if let Some(target) = target {
        out.push_str(&controls(target));
    }
    writeln!(out, "</{element}>").expect("writing to a string cannot fail");
}

/// The lines in `rows`, each fold among them as a `<details>` summarized by the line it folds under.
fn lines(
    out: &mut String,
    page: &Text,
    rows: Range<usize>,
    folds: &mut Peekable<slice::Iter<'_, Fold>>,
    controls: Controls<'_>,
    replacing: Replacing<'_>,
) {
    let row = |fold: u32| usize::try_from(fold).expect("a row fits in memory");
    let cursor = row(page.cursor);
    let mut at = rows.start;
    while at < rows.end {
        if let Some(strip) = page.tabs.as_ref().filter(|strip| row(strip.start) == at) {
            tabs(out, &strip.tabs);
            at = row(strip.end) + 1;
            continue;
        }
        if let Some(instead) = page.lines[at].target.as_ref().and_then(replacing) {
            out.push_str(&instead);
            at += 1;
            continue;
        }
        // Folds starting on one line fold as the widest of them.
        let mut end = None;
        while let Some(fold) = folds.next_if(|fold| row(fold.start) == at) {
            end = end.max(Some(row(fold.end)));
        }
        match end {
            Some(end) => {
                out.push_str("<details open>\n");
                line(out, "summary", &page.lines[at], cursor == at, controls);
                lines(out, page, at + 1..end + 1, folds, controls, replacing);
                out.push_str("</details>\n");
                at = end + 1;
            }
            None => {
                line(out, "div", &page.lines[at], cursor == at, controls);
                at += 1;
            }
        }
    }
}

/// `page` as an element of its own, each line that leads somewhere followed by its `controls`
/// or stood in for as `replacing` says, and the line its cursor starts on marked for the keys to
/// find.
pub fn page(page: &Text, controls: Controls<'_>, replacing: Replacing<'_>) -> String {
    let mut out = String::from("<main class=\"page\">\n");
    let mut folds = page.folds.iter().peekable();
    lines(&mut out, page, 0..page.lines.len(), &mut folds, controls, replacing);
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

/// A whole document holding `body`, which is HTML already. Its head names the `viewer` it is for,
/// if there is one yet, followed by HTML of what they can do about being them, and the view
/// stepping out of it leads `up` to.
pub fn document(
    title: &str,
    viewer: Option<(&Identity, &str)>,
    up: Option<&View>,
    syncing: &Status,
    body: &str,
) -> String {
    let up = up.map_or_default(|up| format!("<link rel=\"up\" href=\"{}\">\n", escape(&up.href())));
    let viewer = viewer.map_or_default(|(viewer, controls)| {
        format!(" <span class=\"muted\">{}</span>{controls}", escape(viewer.as_ref()))
    });
    format!(
        "<!DOCTYPE html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<title>{title} · Cabaret</title>
<link rel=\"stylesheet\" href=\"/style.css\">
<script src=\"/keys.js\" defer></script>
{up}</head>
<body>
<header><a href=\"/\">Cabaret</a>{viewer}</header>
{body}{warning}</body>
</html>
",
        title = escape(title),
        warning = warning(syncing),
    )
}

/// What the action that led to a page did, said above it.
pub fn notice(text: &str) -> String { format!("<p class=\"notice\" role=\"status\">{}</p>\n", escape(text)) }

/// A form posting `submission`, as a button saying `label` that `key` presses.
pub fn button(submission: &Submission, label: &str, key: Option<&str>) -> String {
    form(submission, None, label, key, None)
}

/// A link beside the text `view` opens to edit, which `key` follows.
pub fn edit(view: &View) -> String {
    let key = view.key().map_or_default(|key| format!(" data-key=\"{key}\""));
    let href = escape(&view.href());
    format!("<a class=\"edit\"{key} href=\"{href}#editing\" title=\"Edit\" aria-label=\"Edit\">✎</a>")
}

/// `text` leading to `view`.
pub fn link(view: &View, text: &str) -> String { format!("<a href=\"{}\">{}</a>", escape(&view.href()), escape(text)) }

/// How a field open to edit is filled in.
#[derive(Clone, Copy)]
pub enum Entry<'a> {
    Line,
    Text,
    /// Something new, whatever the submission holds, hinted at by `prompt` and completed from
    /// `suggestions`.
    Asked {
        prompt: &'a str,
        suggestions: &'a [String],
    },
}

/// A form posting `submission` with its `field` open to edit, in place of what it edits; saving
/// and cancelling both lead back to where it was shown.
pub fn editor(submission: &Submission, field: &'static str, entry: Entry<'_>) -> String {
    let form = form(submission, Some((field, entry)), "Save", None, None);
    let back = escape(&submission.back.href());
    format!("<div class=\"editing\" id=\"editing\">{form} <a href=\"{back}\">Cancel</a></div>\n")
}

/// A form posting `submission` once its `field` is filled in, under a button saying `label`;
/// `key` goes to the field.
pub fn asking(submission: &Submission, field: &'static str, entry: Entry<'_>, label: &str, key: &str) -> String {
    form(submission, Some((field, entry)), label, Some(key), None)
}

/// A line of a page as `label` and the controls that change what it names.
pub fn field(label: &str, controls: &str) -> String {
    format!("<div class=\"line field\"><span class=\"label\">{}</span> {controls}</div>\n", escape(label))
}

/// One of several things on a line: `shown`, with a way to take it away, and what that is called,
/// when `remove` is given.
pub fn chip(shown: &str, remove: Option<(&Submission, &str)>) -> String {
    let remove = remove.map_or_default(|(remove, hint)| form(remove, None, "×", None, Some(hint)));
    format!("<span class=\"chip\">{shown}{remove}</span>")
}

/// Choices of which `chosen` holds now, each other a button posting its submission, pressed by
/// the key it is given with.
pub fn choice(chosen: &str, options: &[(String, Submission, Option<&str>)]) -> String {
    let mut out = String::from("<span class=\"choice\">");
    for (name, submission, key) in options {
        if name == chosen {
            write!(out, "<b aria-current=\"true\">{}</b>", escape(name)).expect("writing to a string cannot fail");
        } else {
            out.push_str(&button(submission, name, *key));
        }
    }
    out + "</span>"
}

/// `hint` says what a button too terse to say it does.
fn form(
    submission: &Submission,
    editing: Option<(&'static str, Entry<'_>)>,
    label: &str,
    key: Option<&str>,
    hint: Option<&str>,
) -> String {
    let key = key.map_or_default(|key| format!(" data-key=\"{key}\""));
    let (field_key, button_key) = if editing.is_some() { (key.as_str(), "") } else { ("", key.as_str()) };
    let mut out = format!("<form method=\"post\" action=\"{}\">", action::PATH);
    for (name, value) in submission.fields() {
        let value = escape(&value);
        match editing.filter(|(field, _)| *field == name) {
            Some((_, Entry::Asked { prompt, suggestions })) => {
                let prompt = escape(prompt);
                write!(out, "<input name=\"{name}\"{field_key} placeholder=\"{prompt}\" size=\"24\" required")
                    .expect("writing to a string cannot fail");
                if suggestions.is_empty() {
                    write!(out, ">")
                } else {
                    write!(out, " list=\"{name}-suggestions\"><datalist id=\"{name}-suggestions\">")
                        .expect("writing to a string cannot fail");
                    for suggestion in suggestions {
                        write!(out, "<option value=\"{}\">", escape(suggestion))
                            .expect("writing to a string cannot fail");
                    }
                    write!(out, "</datalist>")
                }
            }
            Some((_, Entry::Text)) => {
                let rows = value.lines().count().max(6) + 2;
                write!(
                    out,
                    "<textarea name=\"{name}\"{field_key} rows=\"{rows}\" cols=\"100\" autofocus>{value}</textarea>"
                )
            }
            Some((_, Entry::Line)) => {
                write!(out, "<input name=\"{name}\"{field_key} value=\"{value}\" size=\"80\" autofocus>")
            }
            None => write!(out, "<input type=\"hidden\" name=\"{name}\" value=\"{value}\">"),
        }
        .expect("writing to a string cannot fail");
    }
    let hint = hint.map_or_default(|hint| format!(" title=\"{0}\" aria-label=\"{0}\"", escape(hint)));
    write!(out, "<button{button_key}{hint}>{}</button></form>", escape(label))
        .expect("writing to a string cannot fail");
    out
}
