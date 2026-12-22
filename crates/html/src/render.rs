//! What each view shows and offers to do there, as HTML.

use cabaret_lib::{Cabaret, DiffView, Hints, Page, Pathspec, Result, Route};

use crate::{
    change,
    command::{self, Host},
    home, markup,
    view::View,
};

/// The page `view` opens as `cabaret` sees it, for a document of `host`'s to hold.
pub fn page(cabaret: &Cabaret, view: &View, host: Host) -> Result<String> {
    let (page, editing) = match view {
        View::Page(route) => (cabaret.page(route)?, None),
        View::Edit { change, field } => {
            (cabaret.page(&Route::Show { change: change.clone(), land: None })?, Some(*field))
        }
        View::Diff { change, land, view, paths } => {
            let pathspecs: Vec<_> = paths.iter().map(Pathspec::literal).collect();
            (cabaret.diff_page(cabaret_lib::ChangeAt { change, land: *land }, *view, &pathspecs)?, None)
        }
        View::Folder { change, land, view, folder } => {
            let at = cabaret_lib::ChangeAt { change, land: *land };
            (cabaret.diff_page(at, *view, &[Pathspec::literal(folder)])?, None)
        }
        View::Line { change, path, line: _ } => {
            (cabaret.diff_page(change, DiffView::Diff, &[Pathspec::literal(path)])?, None)
        }
    };
    let body = match &page {
        Page::Home { home, section } => home::page(cabaret, home, *section, host)?,
        Page::Change(page) => change::page(cabaret, page, editing, host)?,
    };
    let hints = match cabaret.hints()? {
        Hints::Shown => " hints",
        Hints::Hidden => "",
    };
    let up = view.up().map(|up| markup::up(cabaret, &up)).transpose()?.unwrap_or_default();
    let menu = match (host, view.route()) {
        (Host::Editor, Some(route)) => command::menu(&route),
        _ => String::new(),
    };
    Ok(format!("<main class=\"page{hints}\">\n{up}{body}{menu}</main>\n"))
}
