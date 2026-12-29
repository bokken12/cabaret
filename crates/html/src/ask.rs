//! What a browser asks before acting, each a page of its own that opens over the one asking.

use std::collections::BTreeSet;

use cabaret_lib::{Cabaret, Result};

use crate::{
    action::{Action, Submission},
    markup,
    view::{Ask, View},
};

pub fn page(cabaret: &Cabaret, ask: &Ask) -> Result<String> {
    let action = match ask {
        Ask::Create => Action::CreateChild { change: cabaret.trunk()?, title: String::new() },
        Ask::CreateChild(change) => Action::CreateChild { change: change.clone(), title: String::new() },
        Ask::CreateParent(change) => Action::CreateParent { change: change.clone(), title: String::new() },
    };
    let view = View::Ask(ask.clone());
    let back = view.up().expect("what asks is asked from somewhere");
    let create = Submission { action, allow: BTreeSet::new(), back: back.clone() };
    let answer = markup::answer(&create, "title", "title of the new change", "Create");
    Ok(markup::ask(&view.title(cabaret)?, &answer, &back))
}
