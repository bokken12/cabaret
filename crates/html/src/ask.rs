//! What a browser asks before acting, each a page of its own that opens over the one asking.

use std::collections::BTreeSet;

use cabaret_lib::{Cabaret, ChangeId, DiffView, Identity, Result};

use crate::{
    action::{Action, Submission},
    markup::{self, Choice},
    view::{Ask, Toward, View},
};

pub fn page(cabaret: &Cabaret, ask: &Ask) -> Result<String> {
    let view = View::Ask(ask.clone());
    let back = view.up().expect("what asks is asked from somewhere");
    let submission = |action| Submission { action, allow: BTreeSet::new(), back: back.clone() };
    let create = |action| markup::answer(&submission(action), "title", "title of the new change", "Create");
    let answers = match ask {
        Ask::Create => create(Action::CreateChild { change: cabaret.trunk()?, title: String::new() }),
        Ask::CreateChild(change) => create(Action::CreateChild { change: change.clone(), title: String::new() }),
        Ask::CreateParent(change) => create(Action::CreateParent { change: change.clone(), title: String::new() }),
        Ask::RemoveOwner(change) => {
            let owners = cabaret.snapshot(&**change)?.owners;
            let remove = |owner: &Identity| Action::RemoveOwner { change: change.clone(), owner: owner.clone() };
            match owners.first() {
                Some(owner) => {
                    let choices: Vec<_> =
                        owners.iter().map(|each| Choice { value: each.to_string(), label: each.to_string() }).collect();
                    markup::pick(&submission(remove(owner)), "owner", &choices)
                }
                None => markup::none("owners"),
            }
        }
        Ask::RemoveParent(change) => {
            let parents = cabaret.snapshot(&**change)?.parents;
            let remove = |parent: &ChangeId| Action::RemoveParent { change: change.clone(), parent: parent.clone() };
            match parents.first() {
                Some(parent) => markup::pick(&submission(remove(parent)), "parent", &named(cabaret, &parents)?),
                None => markup::none("parents"),
            }
        }
        Ask::Step { change, toward, view } => {
            let steps = steps(cabaret, change, *toward)?;
            let link = |to: &ChangeId| Ok((step(to, *view), cabaret.name(to)?));
            match steps.is_empty() {
                true => markup::none(&toward.to_string()),
                false => markup::pick_view(&steps.iter().map(link).collect::<Result<Vec<_>>>()?),
            }
        }
    };
    Ok(markup::ask(&view.title(cabaret)?, &answers, &back))
}

/// Where `ask` leads without asking, as there is nothing to choose between.
pub fn settled(cabaret: &Cabaret, ask: &Ask) -> Result<Option<View>> {
    let Ask::Step { change, toward, view } = ask else { return Ok(None) };
    let steps = steps(cabaret, change, *toward)?;
    Ok(match (steps.first(), steps.len()) {
        (Some(only), 1) => Some(step(only, *view)),
        _ => None,
    })
}

fn steps(cabaret: &Cabaret, change: &ChangeId, toward: Toward) -> Result<BTreeSet<ChangeId>> {
    match toward {
        Toward::Parents => Ok(cabaret.snapshot(&**change)?.parents),
        Toward::Children => cabaret.children(change),
    }
}

fn step(to: &ChangeId, view: Option<DiffView>) -> View {
    match view {
        Some(view) => View::files(to.into(), view),
        None => View::show(to),
    }
}

fn named(cabaret: &Cabaret, changes: &BTreeSet<ChangeId>) -> Result<Vec<Choice>> {
    changes.iter().map(|id| Ok(Choice { value: id.to_string(), label: cabaret.name(id)? })).collect()
}
