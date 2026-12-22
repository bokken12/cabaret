//! What each view shows and offers to do there, as HTML.

use cabaret_lib::{Cabaret, Hints, Page, Pathspec, Result, Route};

use crate::{change, home, markup, view::View};

/// The page `view` opens as `cabaret` sees it, for a document to hold.
pub fn page(cabaret: &Cabaret, view: &View) -> Result<String> {
    let (page, editing) = match view {
        View::Page(route) => (cabaret.page(route)?, None),
        View::Edit { change, field } => {
            (cabaret.page(&Route::Show { change: change.clone(), land: None })?, Some(*field))
        }
        View::Diff { change, land, view, paths } => {
            let pathspecs: Vec<_> = paths.iter().map(Pathspec::literal).collect();
            (cabaret.diff_page(cabaret_lib::ChangeAt { change, land: *land }, *view, &pathspecs)?, None)
        }
    };
    let body = match &page {
        Page::Home { home, section } => home::page(home, *section)?,
        Page::Change(page) => change::page(cabaret, page, editing)?,
    };
    let hints = match cabaret.hints()? {
        Hints::Shown => " hints",
        Hints::Hidden => "",
    };
    let up = view.up().map_or_default(|up| markup::up(&up));
    Ok(format!("<main class=\"page{hints}\">\n{up}{body}</main>\n"))
}
