//! The pieces pages are built from.
//!
//! A `data-row` is a line the keyboard's cursor stops at, `data-cursor` the one it starts on, and
//! `data-key` names the key that presses an element.

use std::fmt::Write as _;

use cabaret_lib::{Cabaret, ChangeIdRef, Result};

use crate::{
    action::{self, Action, Submission},
    sequence::{self, Sequence},
    view::{Field, View},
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

fn pressed_by(key: Option<&str>) -> String { key.map_or_default(|key| format!(" data-key=\"{key}\"")) }

/// A page saying only `text`.
pub fn message(text: &str) -> String {
    format!("<main class=\"page\">\n<p class=\"empty\">{}</p>\n</main>\n", escape(text))
}

/// A dialog over the page `again` leads back to: why its action was refused, offering it with that allowed.
pub fn refused(cabaret: &Cabaret, why: &[String], again: &Submission) -> Result<String> {
    refusal(cabaret, &again.action, why, &button(again, PROCEED, None), &again.back)
}

/// [`refused`] for `action` among others, offering to go on from it.
pub fn refused_among(cabaret: &Cabaret, action: &Action, why: &[String], again: &Sequence) -> Result<String> {
    let hidden: String = again
        .fields()
        .iter()
        .map(|(name, value)| format!("<input type=\"hidden\" name=\"{name}\" value=\"{}\">", escape(value)))
        .collect();
    let again_form =
        format!("<form method=\"post\" action=\"{}\">{hidden}<button>{PROCEED}</button></form>", sequence::PATH);
    refusal(cabaret, action, why, &again_form, &again.back)
}

const PROCEED: &str = "Proceed anyway";

fn refusal(cabaret: &Cabaret, action: &Action, why: &[String], again: &str, back: &View) -> Result<String> {
<<<<<<< banter-lethargic-qsnyrgfe
    let asks = format!("{} anyway?", action.command(cabaret)?);
||||||| base
    let does = action.kind.to_string().replace('-', " ");
    let (initial, rest) = does.split_at(1);
    let asks = format!("{}{rest} {} anyway?", initial.to_uppercase(), cabaret.called(&action.change)?);
=======
    let does = action.to_string().replace('-', " ");
    let (initial, rest) = does.split_at(1);
    let asks = format!("{}{rest} {} anyway?", initial.to_uppercase(), cabaret.called(action.change())?);
>>>>>>> fantasy-average-0494pdac
    let why: String = why.iter().map(|why| format!("<li>{}</li>\n", escape(why))).collect();
    Ok(format!(
        "<dialog class=\"over refusal\" aria-labelledby=\"refusal\" open>\n<div>\n<h1 id=\"refusal\">{}</h1>\n\
         <ul>\n{why}</ul>\n<div class=\"actions\"><span class=\"primary\">{again}</span>\
         <a class=\"button\" rel=\"up\" href=\"{}\">Cancel</a></div>\n</div>\n</dialog>\n",
        escape(&asks),
        escape(&back.href()),
    ))
}

/// What the action that led to a page did, said over it.
pub fn notice(text: &str) -> String { format!("<p class=\"notice\" role=\"status\">{}</p>\n", escape(text)) }

/// `text` leading to `view`.
pub fn link(view: &View, text: &str) -> String { format!("<a href=\"{}\">{}</a>", escape(&view.href()), escape(text)) }

/// The way out to `view`, which the page sits in.
pub fn up(cabaret: &Cabaret, view: &View) -> Result<String> {
    let (href, title) = (escape(&view.href()), escape(&view.title(cabaret)?));
    Ok(format!("<a class=\"up\" rel=\"up\" href=\"{href}\">‹ {title}</a>\n"))
}

/// [`link`] looking like a button, which `key` follows.
pub fn button_link(view: &View, text: &str, key: Option<&str>) -> String {
    format!("<a class=\"button\"{} href=\"{}\">{}</a>", pressed_by(key), escape(&view.href()), escape(text))
}

/// A change by its id, leading to it as it now is.
pub fn id_link(change: &ChangeIdRef) -> String {
    format!("<a class=\"id\" href=\"{}\">{}</a>", escape(&View::show(change).href()), escape(&change.to_string()))
}

/// A change by its title, or its id when it has none, leading to it as it now is.
pub fn change_link(cabaret: &Cabaret, change: &ChangeIdRef) -> Result<String> {
    Ok(link(&View::show(change), &cabaret.name(change)?))
}

/// One of the pages a strip of tabs leads between.
pub struct Tab<'a> {
    pub view: View,
    pub name: &'a str,
    pub count: Option<usize>,
    pub showing: bool,
}

pub fn tabs(tabs: &[Tab<'_>]) -> String {
    let mut out = String::from("<nav class=\"tabs\">");
    for Tab { view, name, count, showing } in tabs {
        let count = count.map_or_default(|count| {
            let none = if count == 0 { " none" } else { "" };
            format!(" <span class=\"count{none}\">{count}</span>")
        });
        let current = if *showing { " aria-current=\"page\"" } else { "" };
        let (key, href) = (pressed_by(view.key()), escape(&view.href()));
        write!(out, "<a{key} href=\"{href}\"{current}>{name}{count}</a>").expect("writing to a string cannot fail");
    }
    out + "</nav>\n"
}

/// A link beside `field` opening it to edit in `view`.
pub fn edit(view: &View, field: Field) -> String {
    let (key, href, field) = (pressed_by(view.key()), escape(&view.href()), field.to_string());
    format!("<a class=\"edit\"{key} href=\"{href}\" title=\"Edit {field}\" aria-label=\"Edit {field}\">✎</a>")
}

/// A link opening `view` to add what `label` says.
pub fn add(view: &View, label: &str) -> String {
    let (key, href, label) = (pressed_by(view.key()), escape(&view.href()), escape(label));
    format!("<a class=\"add\"{key} href=\"{href}\" title=\"{label}\" aria-label=\"{label}\">+</a>")
}

/// A fact about a change: `label`, and `value` as HTML.
pub fn fact(label: &str, value: &str) -> String {
    format!("<div class=\"fact\" data-row><dt>{}</dt><dd>{value}</dd></div>\n", escape(label))
}

/// One of several things in a fact: `shown` as HTML, with a way to take it away, and what that is
/// called and the key that presses it, when `remove` is given.
pub fn chip(shown: &str, remove: Option<(&Submission, &str, Option<&str>)>) -> String {
    let remove = remove.map_or_default(|(remove, hint, key)| form(remove, None, "×", key, Some(hint)));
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

/// How a field open to edit is filled in.
#[derive(Clone, Copy)]
pub enum Entry<'a> {
    Line,
    Text,
    /// Something new, whatever the submission holds, hinted at by `prompt`.
    Asked {
        prompt: &'a str,
    },
    /// One of `choices`, whatever the submission holds, hinted at by `prompt`.
    Chosen {
        prompt: &'a str,
        choices: &'a [Choice],
    },
}

/// A value a field may take, shown as `label`.
pub struct Choice {
    pub value: String,
    pub label: String,
}

/// A form posting `submission`, as a button saying `label` that `key` presses.
pub fn button(submission: &Submission, label: &str, key: Option<&str>) -> String {
    form(submission, None, label, key, None)
}

/// A form posting `submission` by a button saying `label`, with its `field` open to edit, in place of what it edits;
/// posting and cancelling both lead back to where it was shown.
pub fn editor(submission: &Submission, field: Field, entry: Entry<'_>, label: &str) -> String {
    let form = form(submission, Some((&field.to_string(), entry)), label, None, None);
    let back = escape(&submission.back.href());
    format!("<div class=\"editing\">{form} <a href=\"{back}\">Cancel</a></div>\n")
}

/// A form posting `submission` once its `field` is filled in, folded away under a `+` until asked
/// for; `key` unfolds it and goes to the field.
pub fn asking(submission: &Submission, field: &'static str, entry: Entry<'_>, label: &str, key: &str) -> String {
    let form = form(submission, Some((field, entry)), label, Some(key), None);
    format!(
        "<details class=\"ask\"><summary title=\"{0}\" aria-label=\"{0}\">+</summary>{form}</details>",
        escape(label)
    )
}

/// A page asking what `asks` says, answered by `answers` or not at all, which leads to `back`.
pub fn ask(asks: &str, answers: &str, back: &View) -> String {
    format!(
        "<main class=\"page\">\n<h1>{}</h1>\n{answers}\n<a rel=\"up\" href=\"{}\">Cancel</a>\n</main>\n",
        escape(asks),
        escape(&back.href()),
    )
}

/// What a page asking which of its `kind` says when there are none.
pub fn none(kind: &str) -> String { format!("<p class=\"empty\">no {kind}</p>") }

/// A button posting `submission` about the files selected in place of its own, or else about what the
/// cursor is on.
pub fn of_files(submission: &Submission, label: &str, key: &str) -> String {
    button(submission, label, Some(key)).replacen("<form", "<form data-of-files", 1)
}

/// A form posting `submission` once its `field` is filled in.
pub fn answer(submission: &Submission, field: &'static str, prompt: &str, label: &str) -> String {
    form(submission, Some((field, Entry::Asked { prompt })), label, None, None)
}

/// A choice of one of `choices` as the `field` of `submission`, which typing narrows down.
pub fn pick(submission: &Submission, field: &str, choices: &[Choice]) -> String {
    let hidden: String = submission
        .fields()
        .iter()
        .filter(|(name, _)| *name != field)
        .map(|(name, value)| format!("<input type=\"hidden\" name=\"{name}\" value=\"{}\">", escape(value)))
        .collect();
    let choices: String = choices
        .iter()
        .enumerate()
        .map(|(index, Choice { value, label })| {
            let picked = if index == 0 { " picked" } else { "" };
            format!(
                "<button name=\"{field}\" class=\"choice{picked}\" value=\"{}\">{}</button>",
                escape(value),
                escape(label)
            )
        })
        .collect();
    let form = format!("<form method=\"post\" action=\"{}\">{hidden}{choices}</form>", action::PATH);
    picker(&form)
}

/// A choice of one of `views` to go to, by what each is called, which typing narrows down.
pub fn pick_view(views: &[(View, String)]) -> String {
    let views: String = views
        .iter()
        .enumerate()
        .map(|(index, (view, name))| {
            let picked = if index == 0 { " picked" } else { "" };
            format!("<a class=\"choice{picked}\" href=\"{}\">{}</a>", escape(&view.href()), escape(name))
        })
        .collect();
    picker(&format!("<nav>{views}</nav>"))
}

fn picker(choices: &str) -> String {
    format!(
        "<div class=\"picker\">\n<input placeholder=\"filter\" aria-label=\"Filter\" autocomplete=\"off\" autofocus>\n\
         {choices}\n</div>"
    )
}

/// [`button_link`] to a page [asking](ask) something, which opens over the one it is on.
pub fn asking_link(view: &View, text: &str) -> String {
    let (key, href) = (pressed_by(view.key()), escape(&view.href()));
    format!("<a class=\"button\"{key} data-over href=\"{href}\">{}</a>", escape(text))
}

/// `hint` says what a button too terse to say it does.
fn form(
    submission: &Submission,
    editing: Option<(&str, Entry<'_>)>,
    label: &str,
    key: Option<&str>,
    hint: Option<&str>,
) -> String {
    let key = pressed_by(key);
    let (field_key, button_key) = if editing.is_some() { (key.as_str(), "") } else { ("", key.as_str()) };
    let mut out = format!("<form method=\"post\" action=\"{}\">", action::PATH);
    for (name, value) in submission.fields() {
        let value = escape(&value);
        match editing.filter(|(field, _)| *field == name) {
            Some((_, Entry::Asked { prompt })) => {
                let prompt = escape(prompt);
                write!(out, "<input name=\"{name}\"{field_key} placeholder=\"{prompt}\" size=\"24\" required>")
            }
            Some((_, Entry::Chosen { prompt, choices })) => {
                let prompt = escape(prompt);
                let choices: String = choices
                    .iter()
                    .map(|Choice { value, label }| {
                        format!("<option value=\"{}\">{}</option>", escape(value), escape(label))
                    })
                    .collect();
                write!(
                    out,
                    "<select name=\"{name}\"{field_key} required autofocus>\
                     <option value=\"\" selected disabled>{prompt}</option>{choices}</select>"
                )
            }
            Some((_, Entry::Text)) => {
                let rows = value.lines().count().max(6) + 2;
                write!(out, "<textarea name=\"{name}\"{field_key} rows=\"{rows}\" autofocus>\n{value}</textarea>")
            }
            Some((_, Entry::Line)) => write!(out, "<input name=\"{name}\"{field_key} value=\"{value}\" autofocus>"),
            None => write!(out, "<input type=\"hidden\" name=\"{name}\" value=\"{value}\">"),
        }
        .expect("writing to a string cannot fail");
    }
    let hint = hint.map_or_default(|hint| format!(" title=\"{0}\" aria-label=\"{0}\"", escape(hint)));
    write!(out, "<button{button_key}{hint}>{}</button></form>", escape(label))
        .expect("writing to a string cannot fail");
    out
}
