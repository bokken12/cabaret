//! What pages shown in an editor offer beyond the web UI: commands of its extension, which can ask
//! more of the user than a form can and reach the workspaces on their device.

use cabaret_lib::{ChangeId, DiffView, Route};

use crate::{
    markup::{self, escape},
    sequence::Each,
    view::{Ask, Toward, View},
};

/// What shows a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    Browser,
    Editor,
}

/// A command of the extension, acting on what the page or its cursor is about, and the key that runs
/// it from the page.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub id: &'static str,
    pub key: &'static str,
}

const fn command(id: &'static str, key: &'static str) -> Command { Command { id, key } }

pub const ADD_PARENT: Command = command("cabaret.addParent", "!pa");
pub const REMOVE_OWNER: Command = command("cabaret.removeOwner", "!or");
pub const REMOVE_PARENT: Command = command("cabaret.removeParent", "!pr");
pub const FIX_PARENTS: Command = command("cabaret.fixParents", "!pf");
pub const STEP_UP: Command = command("cabaret.stepUp", "^");
pub const STEP_DOWN: Command = command("cabaret.stepDown", "$");
pub const ARCHIVE: Command = command("cabaret.toggleArchived", "!a");
pub const LAND: Command = command("cabaret.land", "!l");
pub const REBASE: Command = command("cabaret.rebase", "!r");
pub const MARK: Command = command("cabaret.mark", "!m");
/// Off trunk, wherever the cursor is.
pub const CREATE_CHANGE: Command = command("cabaret.createChange", "!n");
pub const VIEW_AS: Command = command("cabaret.viewAs", "@");
pub const CREATE_CHILD: Command = command("cabaret.createChild", "!c");
pub const CREATE_PARENT: Command = command("cabaret.createParent", "!pc");
pub const CREATE_WORKSPACE: Command = command("cabaret.createWorkspace", "!wc");
pub const DELETE_WORKSPACE: Command = command("cabaret.deleteWorkspace", "!wd");
pub const GOTO_WORKSPACE: Command = command("cabaret.gotoWorkspace", "!wg");
pub const COMMIT_ALL: Command = command("cabaret.commitAll", "!C");
pub const COMMIT_SELECTED: Command = command("cabaret.commitSelected", "!c");
pub const DISCARD_SELECTED: Command = command("cabaret.discardSelected", "!-c");

/// Pressed by enter too, which leads where the cursor is unless files are selected.
pub const OPEN_DIFFS: Command = command("cabaret.stepIn", "enter");

const ANYWHERE: [(&str, Command); 5] = [
    ("Refresh", command("cabaret.refresh", "R")),
    ("View as someone else", VIEW_AS),
    ("Close", command("workbench.action.closeActiveEditor", "q")),
    ("Go to a parent", STEP_UP),
    ("Go to a child", STEP_DOWN),
];

const ON_HOME: [(&str, Command); 3] = [
    ("Diff", command("cabaret.diff", "d")),
    ("Review", command("cabaret.review", "r")),
    ("Workspace diff", command("cabaret.workspaceDiff", "w")),
];

const ON_CHANGE: [(&str, Command); 15] = [
    ("Create child", CREATE_CHILD),
    ("Create parent", CREATE_PARENT),
    ("Add owner", command("cabaret.addOwner", "!oa")),
    ("Remove owner", REMOVE_OWNER),
    ("Add parent", ADD_PARENT),
    ("Remove parent", REMOVE_PARENT),
    ("Fix parents", FIX_PARENTS),
    ("Land", LAND),
    ("Rebase", REBASE),
    ("Archive or unarchive", ARCHIVE),
    ("Endorse or withdraw", command("cabaret.toggleEndorsed", "!e")),
    ("Widen reviewing", command("cabaret.widenReviewing", "!v")),
    ("Create workspace", CREATE_WORKSPACE),
    ("Delete workspace", DELETE_WORKSPACE),
    ("Go to workspace", GOTO_WORKSPACE),
];

/// What a change's own page has under each key, which a browser presses there from the other pages
/// showing the change.
const ON_CHANGE_PAGE: [(&str, &str); 16] = [
    ("Diff", "d"),
    ("Review", "r"),
    ("Edit title", "!t"),
    ("Edit description", "!d"),
    ("Create child", CREATE_CHILD.key),
    ("Create parent", CREATE_PARENT.key),
    ("Add owner", "!oa"),
    ("Remove owner", REMOVE_OWNER.key),
    ("Add parent", ADD_PARENT.key),
    ("Remove parent", REMOVE_PARENT.key),
    ("Fix parents", FIX_PARENTS.key),
    ("Land", LAND.key),
    ("Rebase", REBASE.key),
    ("Archive or unarchive", ARCHIVE.key),
    ("Endorse or withdraw", "!e"),
    ("Widen reviewing", "!v"),
];

const STEPS: [(&str, &str); 2] = [("Go to a parent", STEP_UP.key), ("Go to a child", STEP_DOWN.key)];

/// What keys do to each change selected at home.
const ON_EACH: [(&str, Each); 5] = [
    (REBASE.key, Each::Rebase),
    (LAND.key, Each::Land),
    (ARCHIVE.key, Each::ToggleArchived),
    ("!e", Each::ToggleEndorsed),
    ("!v", Each::WidenReviewing),
];

/// A button doing `each` to the changes selected, or else what `key` does to the one the cursor is on.
fn each_button(label: &str, key: &str, each: Each) -> String {
    format!("<button data-on-change data-each=\"{}\" data-key=\"{key}\">{label}</button>", each.name())
}

/// What to do with the changes selected at home.
pub fn on_changes_selected(host: Host) -> String {
    let acts = [
        ("Rebase", REBASE, Each::Rebase),
        ("Land", LAND, Each::Land),
        ("Archive or unarchive", ARCHIVE, Each::ToggleArchived),
    ];
    let act = |(label, command, each): (&str, Command, Each)| match host {
        Host::Browser => each_button(label, command.key, each),
        Host::Editor => button(command, label),
    };
    acts.map(act).concat()
}

/// A button running `command`.
pub fn button(command: Command, label: &str) -> String {
    let Command { id, key } = command;
    format!("<button data-command=\"{id}\" data-key=\"{key}\">{}</button>", escape(label))
}

/// A button showing the diffs of the files selected, which enter presses too while any are.
pub fn open_selected(host: Host) -> String {
    match host {
        Host::Browser => "<button data-selection=\"open\" data-opens>Open diffs</button>".to_owned(),
        Host::Editor => format!("<button data-command=\"{}\" data-opens>Open diffs</button>", OPEN_DIFFS.id),
    }
}

/// A button running `command` where its key means something else.
pub fn keyless_button(command: Command, label: &str) -> String {
    format!("<button data-command=\"{}\">{}</button>", command.id, escape(label))
}

/// An unseen button whose key only `says` why there is nothing for it to do.
pub fn saying(command: Command, says: &str) -> String {
    format!("<button data-says data-key=\"{}\">{}</button>", command.key, escape(says))
}

/// `main`, a button, with the rarer `others` in a menu that opens beside it, which says they are
/// `label`. A page holds one at most.
pub fn split_button(main: &str, label: &str, others: &str) -> String {
    let label = escape(label);
    format!(
        "<div class=\"split\">{main}\
         <button popovertarget=\"others\" title=\"{label}\" aria-label=\"{label}\">▾</button>\
         <div id=\"others\" popover>{others}</div></div>"
    )
}

/// What a row is, by which the extension's manifest says what to offer where it is right-clicked.
#[derive(Debug, Clone, Copy)]
pub enum Context {
    Change,
    Unreviewed,
}

/// The attribute that makes a row a `context` in an editor. Right-clicking it moves the cursor there,
/// which is what the commands act on.
pub fn context(host: Host, context: Context) -> String {
    let section = match (host, context) {
        (Host::Browser, _) => return String::new(),
        (Host::Editor, Context::Change) => "change",
        (Host::Editor, Context::Unreviewed) => "unreviewed",
    };
    let context = format!(r#"{{"webviewSection":"{section}","preventDefaultContextMenuItems":true}}"#);
    format!(" data-vscode-context=\"{}\"", escape(&context))
}

/// What to do with the rows selected, `acts` as buttons, unseen until the page's script has some to
/// count. Its other buttons are the script's own.
pub fn selection(acts: &str) -> String {
    format!(
        "<menu hidden><button data-selection=\"extend\" data-key=\"V\">Select from the cursor on</button></menu>\n\
         <div class=\"selection actions\" hidden><b></b>{acts}<button data-selection=\"clear\">Clear</button></div>\n"
    )
}

/// Every key there is on the page of `view` in `host`, unseen: what the page shows of its own under
/// the same key comes first.
pub fn menu(view: &View, host: Host) -> String {
    match (host, view.route()) {
        (Host::Browser, route) => browser_menu(route.as_ref()),
        (Host::Editor, Some(route)) => editor_menu(&route),
        (Host::Editor, None) => String::new(),
    }
}

/// The keys of the change the page is about, or of the one the cursor is on at home.
fn browser_menu(route: Option<&Route>) -> String {
    let ask = |ask, label| markup::asking_link(&View::Ask(ask), label);
    let step = |change: &ChangeId, view| {
        let step = |toward| Ask::Step { change: change.clone(), toward, view };
        ask(step(Toward::Parents), "Go to a parent") + &ask(step(Toward::Children), "Go to a child")
    };
    // At home these act on every change selected instead, where any are.
    let home = matches!(route, Some(Route::Home { .. }));
    let on_change_page = |keys: &[(&str, &str)]| -> String {
        let button = |&(label, key): &(&str, &str)| match ON_EACH.iter().find(|(on_each, _)| home && *on_each == key) {
            Some((_, each)) => each_button(label, key, *each),
            None => format!("<button data-on-change data-key=\"{key}\">{label}</button>"),
        };
        keys.iter().map(button).collect()
    };
    let (of, keys) = match route {
        None => (None, String::new()),
        Some(Route::Home { .. }) => (None, on_change_page(&STEPS) + &on_change_page(&ON_CHANGE_PAGE)),
        Some(Route::Files { change, land: None, view }) => {
            (Some(change), step(change, Some(*view)) + &on_change_page(&ON_CHANGE_PAGE))
        }
        // The page has the other keys on what it shows, which has a button for each to remove.
        Some(Route::Show { change, land: None }) => {
            let remove = ask(Ask::RemoveOwner(change.clone()), "Remove owner")
                + &ask(Ask::RemoveParent(change.clone()), "Remove parent");
            (None, step(change, None) + &remove)
        }
        // A change as it landed is only reviewed.
        Some(Route::Show { change, land: Some(_) }) => (None, step(change, None)),
        Some(Route::Files { change, land: Some(_), view }) => (None, step(change, Some(*view))),
    };
    let of = of.map_or_default(|change| format!(" data-change-page=\"{}\"", escape(&View::show(change).href())));
    let create = ask(Ask::Create, "Create change");
    format!("<menu hidden{of}>{create}{keys}</menu>\n")
}

fn editor_menu(route: &Route) -> String {
    let home = matches!(route, Route::Home { .. });
    // The workspace page's keys commit its files, and a change as it landed is only reviewed.
    let acts = match route {
        Route::Home { .. } | Route::Show { land: None, .. } => true,
        Route::Files { view, land: None, .. } => *view != DiffView::Workspace,
        Route::Show { .. } | Route::Files { .. } => false,
    };
    let commands = ANYWHERE.iter().chain(ON_HOME.iter().filter(|_| home)).chain(ON_CHANGE.iter().filter(|_| acts));
    let mut buttons: String = commands.map(|(label, command)| button(*command, label)).collect();
    if let Route::Files { view: DiffView::Review, .. } = route {
        buttons.push_str(&button(MARK, "Mark reviewed"));
    }
    format!("<menu hidden>{buttons}</menu>\n")
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    /// `shift+1 o a` as the page's script reads what is typed: `!oa`.
    fn typed(key: &str) -> String {
        key.split(' ')
            .map(|stroke| match stroke {
                "shift+1" => "!".to_owned(),
                "shift+2" => "@".to_owned(),
                "shift+4" => "$".to_owned(),
                "shift+6" => "^".to_owned(),
                _ => stroke.strip_prefix("shift+").map_or_else(|| stroke.to_owned(), str::to_uppercase),
            })
            .collect()
    }

    #[test]
    fn commands_are_those_the_extension_has() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../vscode/package.json")).expect("the manifest is JSON");
        let listed = |what: &str| manifest["contributes"][what].as_array().expect("the manifest lists them").clone();
        let command = |entry: &serde_json::Value| entry["command"].as_str().expect("each names a command").to_owned();
        let declared: BTreeSet<String> = listed("commands").iter().map(command).collect();
        let offered: BTreeMap<&str, &str> = ANYWHERE
            .iter()
            .chain(&ON_HOME)
            .chain(&ON_CHANGE)
            .map(|(_, command)| *command)
            .chain([CREATE_CHANGE, COMMIT_ALL, COMMIT_SELECTED, DISCARD_SELECTED, MARK, OPEN_DIFFS])
            .map(|Command { id, key }| (id, key))
            .collect();
        let unknown: Vec<_> =
            offered.keys().filter(|id| id.starts_with("cabaret.") && !declared.contains(**id)).collect();
        assert!(unknown.is_empty(), "{unknown:?}");

        // Under the same keys where the manifest binds them on file diffs.
        for binding in listed("keybindings") {
            if let Some(key) = offered.get(&*command(&binding)) {
                assert_eq!(*key, typed(binding["key"].as_str().expect("each has a key")), "{binding}");
            }
        }

        // And under the same keys as in a browser, but for those both have from the page itself.
        let keys: BTreeSet<&str> = offered.into_values().collect();
        let browser_only: Vec<_> = ON_CHANGE_PAGE.iter().filter(|(_, key)| !keys.contains(key)).collect();
        assert_eq!(browser_only, [&("Edit title", "!t"), &("Edit description", "!d")]);
    }
}
