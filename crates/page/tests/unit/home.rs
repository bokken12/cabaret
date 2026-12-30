use std::{fmt::Write as _, time::Duration};

use cabaret_page::{Home, HomeDetail, HomeGraph, HomeKey, HomeNode, HomeSection, HomeTree, LastSync, Urgency};
use cabaret_types::{ChangeId, Identity};
use expect_test::expect;

fn key(id: &str) -> HomeKey { id.parse::<ChangeId>().unwrap().into() }

/// Nodes are (id, selected, space-separated parents). Parents that are not listed as nodes are
/// dropped.
fn graph(nodes: &[(&str, bool, &str)]) -> HomeGraph {
    let ids: Vec<&str> = nodes.iter().map(|(id, ..)| *id).collect();
    let nodes = nodes
        .iter()
        .map(|(id, selected, parents)| {
            let node = HomeNode {
                title: None,
                detail: selected.then_some(HomeDetail { status: None, crs: 0, urgency: None }),
                archived: false,
                parents: parents.split_whitespace().filter(|parent| ids.contains(parent)).map(key).collect(),
            };
            (key(id), node)
        })
        .collect();
    HomeGraph { nodes }
}

fn detailed(graph: &mut HomeGraph, id: &str, detail: impl Into<HomeDetail>) {
    graph.nodes.get_mut(&key(id)).unwrap().detail = Some(detail.into());
}

/// Each change once, indented under the parent it nests in, with any others beside it.
fn nested(trees: &[HomeTree<'_>], indent: usize) -> String {
    let mut out = String::new();
    for tree in trees {
        write!(out, "{:indent$}{}", "", tree.id.change).unwrap();
        for parent in &tree.other_parents {
            write!(out, " +{}", parent.change).unwrap();
        }
        out.push('\n');
        out.push_str(&nested(&tree.children, indent + 2));
    }
    out
}

#[test]
fn a_forest_nests_each_change_once_under_its_deepest_parent() {
    let graph = graph(&[
        ("main", false, ""),
        ("a", true, "main"),
        ("b", true, "a"),
        ("c", true, "main"),
        ("deep", true, "main b c"),
        ("even", true, "a c"),
        ("lone", true, ""),
    ]);
    expect![[r#"
        lone
        main
          a
            b
              deep +c +main
            even +c
          c
    "#]]
    .assert_eq(&nested(&graph.forest().unwrap(), 0));
}

/// Siblings, roots and separate stacks each go by the most urgent change stacked on them, then by
/// id, however urgent they are themselves; a change still follows all of its parents.
#[test]
fn stacks_order_by_the_most_urgent_change_in_them() {
    let mut graph = graph(&[
        ("a-lone", true, ""),
        ("b-lone", true, ""),
        ("main", false, ""),
        ("a-chore", true, "main"),
        ("b-stack", true, "main"),
        ("b-stack-a", true, "b-stack"),
        ("b-stack-b", true, "b-stack"),
        ("c-left", true, "main"),
        ("d-right", true, "main"),
        ("e-join", true, "c-left d-right"),
    ]);
    for (id, urgency) in [
        ("b-lone", Urgency::CatchUp),
        ("a-chore", Urgency::Chore),
        ("b-stack", Urgency::CatchUp),
        ("b-stack-b", Urgency::Asked),
        ("d-right", Urgency::Broken),
        ("e-join", Urgency::Sole),
    ] {
        detailed(&mut graph, id, HomeDetail { status: None, crs: 0, urgency: Some(urgency) });
    }
    expect![[r#"
        main
          b-stack
            b-stack-b
            b-stack-a
          d-right
          c-left
            e-join +d-right
          a-chore
        b-lone
        a-lone
    "#]]
    .assert_eq(&nested(&graph.forest().unwrap(), 0));
}

#[test]
fn a_parent_cycle_is_an_error() {
    let graph = graph(&[("a", true, "b"), ("b", true, "a")]);
    expect!["parent cycle involving a"].assert_eq(&format!("{:?}", graph.forest().map(drop).unwrap_err()));
}

fn home(last_sync: Option<LastSync>, workspaces: Option<HomeGraph>) -> Home {
    Home { viewer: Identity("alice@example.com".into()), last_sync, inbox: graph(&[]), outbox: graph(&[]), workspaces }
}

#[test]
fn an_empty_section_says_what_it_would_hold() {
    let home = home(None, Some(graph(&[])));
    let said: Vec<_> =
        home.sections().map(|(section, _)| format!("{}: {}", section.heading(), home.nothing(section))).collect();
    expect![[r#"
        Inbox: nothing waiting on alice@example.com
        Outbox: alice@example.com is waiting on nothing
        Workspaces: no changes checked out in a workspace"#]]
    .assert_eq(&said.join("\n"));
}

#[test]
fn home_without_workspaces_has_no_section_for_them() {
    let home = home(None, None);
    assert!(home.sections().all(|(section, _)| section != HomeSection::Workspaces));
    expect!["Err(home has no workspaces here)"]
        .assert_eq(&format!("{:?}", home.graph(HomeSection::Workspaces).map(drop)));
}

#[test]
fn freshness_is_in_the_largest_whole_unit() {
    let freshness = |last_sync| home(Some(last_sync), None).freshness().unwrap();
    let ages = [0, 59, 60, 119, 120, 3599, 3600, 86399, 86400, 172_800];
    let lines: Vec<String> = std::iter::once(freshness(LastSync::Never))
        .chain(ages.map(|seconds| format!("{seconds}: {}", freshness(LastSync::Ago(Duration::from_secs(seconds))))))
        .collect();
    expect![[r#"
        never synced with origin
        0: synced with origin just now
        59: synced with origin just now
        60: synced with origin 1 minute ago
        119: synced with origin 1 minute ago
        120: synced with origin 2 minutes ago
        3599: synced with origin 59 minutes ago
        3600: synced with origin 1 hour ago
        86399: synced with origin 23 hours ago
        86400: synced with origin 1 day ago
        172800: synced with origin 2 days ago"#]]
    .assert_eq(&lines.join("\n"));
}
