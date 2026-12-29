//! The home page: each section's changes, nested as they are stacked.

use cabaret_lib::{
    Cabaret, Home, HomeDetail, HomeSection, HomeStatus, HomeTree, NextStep, Result, Route, WorkspaceState, name,
};

use crate::{
    command::{self, Context, Host},
    markup::{self, Tab, change_link, escape, tabs},
    view::{Ask, View},
};

pub fn page(cabaret: &Cabaret, home: &Home, section: HomeSection, host: Host) -> Result<String> {
    let strip: Vec<_> = home
        .sections()
        .map(|(tab, graph)| Tab {
            view: View::Page(Route::Home { section: tab }),
            name: tab.heading(),
            count: Some(graph.count()),
            showing: tab == section,
        })
        .collect();
    let actions = match host {
        // The frame around it has whom it is viewed as.
        Host::Browser => markup::asking_link(&View::Ask(Ask::Create), "Create change"),
        Host::Editor => {
            command::button(command::CREATE_CHANGE, "Create change") + &command::button(command::VIEW_AS, "View as…")
        }
    };
    let mut out =
        format!("<header class=\"heading\">\n<h1>Home</h1>\n<div class=\"actions\">{actions}</div>\n</header>\n");
    out.push_str(&tabs(&strip));
    let forest = home.graph(section)?.forest()?;
    if forest.is_empty() {
        out.push_str(&format!("<p class=\"empty\">{}</p>\n", escape(&home.nothing(section))));
    } else {
        out.push_str(&stacks(cabaret, &forest, "stacks", host)?);
        if host == Host::Editor {
            let acts =
                [("Rebase", command::REBASE), ("Land", command::LAND), ("Archive or unarchive", command::ARCHIVE)];
            out.push_str(&command::selection(&acts.map(|(label, act)| command::button(act, label)).concat()));
        }
    }
    if let Some(freshness) = home.freshness() {
        out.push_str(&format!("<footer class=\"freshness\">{}</footer>\n", escape(&freshness)));
    }
    Ok(out)
}

fn stacks(cabaret: &Cabaret, trees: &[HomeTree<'_>], class: &str, host: Host) -> Result<String> {
    let mut out = format!("<ul class=\"{class}\">\n");
    for tree in trees {
        let (row, menu) = (row(cabaret, tree)?, command::context(host, Context::Change));
        out.push_str(&match tree.children.is_empty() {
            true => format!("<li><div class=\"row{}\" data-row{menu}>{row}</div></li>\n", state(tree)),
            false => format!(
                "<li><details open><summary class=\"row{}\" data-row{menu}>{row}</summary>\n{}</details></li>\n",
                state(tree),
                stacks(cabaret, &tree.children, "stack", host)?,
            ),
        });
    }
    Ok(out + "</ul>\n")
}

/// How a row is set apart from the changes the section is about.
fn state(tree: &HomeTree<'_>) -> &'static str {
    match (&tree.node.detail, tree.node.archived) {
        (None, _) => " context",
        (Some(_), true) => " archived",
        (Some(_), false) => "",
    }
}

fn row(cabaret: &Cabaret, tree: &HomeTree<'_>) -> Result<String> {
    let (id, title) = (&tree.id.change, tree.node.title.as_deref());
    let land = tree.id.land.map(|land| land.commit);
    let mut out = format!(
        "<a class=\"title\" href=\"{}\">{}</a>",
        escape(&View::Page(Route::Show { change: id.clone(), land }).href()),
        escape(&name(id, title))
    );
    if land.is_some() {
        out.push_str("<span class=\"badge\">as landed</span>");
    }
    if !tree.other_parents.is_empty() {
        let parents = tree.other_parents.iter().map(|parent| change_link(cabaret, &parent.change));
        let parents = parents.collect::<Result<Vec<_>>>()?;
        out.push_str(&format!("<span class=\"also\">also on {}</span>", parents.join(", ")));
    }
    if let Some(detail) = &tree.node.detail {
        out.push_str(&format!("<span class=\"detail\">{}</span>", details(cabaret, detail)?));
    }
    Ok(out)
}

fn details(cabaret: &Cabaret, HomeDetail { status, crs, urgency: _ }: &HomeDetail) -> Result<String> {
    let count = |count: usize, noun: &str| format!("{count} {noun}{}", if count == 1 { "" } else { "s" });
    let mut out = match status {
        Some(HomeStatus::Review { files }) => {
            format!("<span class=\"badge\">review {}</span>", count(files.get(), "file"))
        }
        Some(HomeStatus::Endorse) => "<span class=\"badge\">endorse</span>".to_owned(),
        Some(HomeStatus::FixCrs) => "<span class=\"badge\">fix CRs</span>".to_owned(),
        Some(HomeStatus::Owned { next_step }) => step(cabaret, next_step)?,
        Some(HomeStatus::Workspace { path, state }) => {
            let path = format!("<span class=\"path\">{}</span>", escape(&path.display().to_string()));
            path + match state {
                WorkspaceState::Clean => "",
                WorkspaceState::Uncommitted => "<span class=\"badge modified\">uncommitted</span>",
                WorkspaceState::Missing => "<span class=\"badge blocked\">missing</span>",
            }
        }
        None => String::new(),
    };
    if *crs > 0 {
        out.push_str(&format!("<span class=\"badge\">{}</span>", count(*crs, "CR")));
    }
    Ok(out)
}

/// What `next` is to do, each change it names leading there.
pub fn step(cabaret: &Cabaret, next: &NextStep) -> Result<String> {
    let (what, changes) = next.phrase();
    let blocked = if next.blocked() { " blocked" } else { "" };
    let changes = changes.iter().map(|change| change_link(cabaret, change)).collect::<Result<Vec<_>>>()?;
    let space = if changes.is_empty() { "" } else { " " };
    Ok(format!("<span class=\"step{blocked}\">{}{space}{}</span>", escape(&what), changes.join(", ")))
}
