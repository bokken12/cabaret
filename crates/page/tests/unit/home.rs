use std::{fmt::Write as _, num::NonZeroUsize, time::Duration};

use cabaret_page::{
    Home, HomeDetail, HomeGraph, HomeKey, HomeNode, HomeSection, HomeStatus, HomeTree, LastSync, NextStep, Target,
    Text, Urgency, WorkspaceState,
};
use cabaret_types::{ChangeId, Identity};
use expect_test::{Expect, expect};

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
                blocked: false,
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

fn titled(graph: &mut HomeGraph, id: &str, title: &str) {
    graph.nodes.get_mut(&key(id)).unwrap().title = Some(title.into());
}

/// Every row leads to the change it labels, as context exactly when unselected, and folds are
/// well-formed.
fn check(nodes: &[(&str, bool, &str)], expect: &Expect) {
    let graph = graph(nodes);
    let page = Text::graph(&graph).unwrap();
    expect.assert_eq(&page.to_string());
    for line in &page.lines {
        let Some(Target::Change { change, context, land: None }) = &line.target else {
            panic!("a home row leads to its change")
        };
        assert_eq!(
            *context,
            graph.nodes[&HomeKey::from(change.clone())].detail.is_none(),
            "{change} is context exactly when unselected"
        );
        let text: String = line.segments.iter().map(|segment| segment.text.as_str()).collect();
        assert!(text.contains(&change.to_string()), "{text:?} does not label {change}");
    }
    let mut open: Vec<u32> = Vec::new();
    for fold in &page.folds {
        assert!(fold.start < fold.end, "a fold hides at least one line");
        assert!(usize::try_from(fold.end).unwrap() < page.lines.len(), "folds stay within the page");
        while open.last().is_some_and(|&end| end < fold.start) {
            open.pop();
        }
        if let Some(&end) = open.last() {
            assert!(fold.end <= end, "folds nest or stay disjoint");
        }
        open.push(fold.end);
    }
}

fn check_folds(nodes: &[(&str, bool, &str)], expect: &Expect) {
    let page = Text::graph(&graph(nodes)).unwrap();
    expect.assert_eq(&super::with_folds(&page, &page.to_string()));
}

#[test]
fn a_linear_stack_renders_as_a_tree() {
    check(
        &[("add-parser", true, "main"), ("parser-tests", true, "add-parser"), ("parser-docs", true, "parser-tests")],
        &expect![[r#"
            ○   add-parser
            ╰─○   parser-tests
              ╰─○   parser-docs
        "#]],
    );
}

#[test]
fn independent_components_pack_with_no_separator() {
    check(
        &[
            ("bump-deps", true, "main"),
            ("docs-typo", true, "main"),
            ("fix-login", true, "main"),
            ("stack-base", true, "main"),
            ("stack-top", true, "stack-base"),
        ],
        &expect![[r#"
            ○   bump-deps
            ○   docs-typo
            ○   fix-login
            ○   stack-base
            ╰─○   stack-top
        "#]],
    );
}

#[test]
fn a_diamond_closes_instead_of_duplicating() {
    check(
        &[
            ("infra-core", true, "main"),
            ("api-routes", true, "infra-core"),
            ("ui-widgets", true, "infra-core"),
            ("integration", true, "api-routes ui-widgets"),
        ],
        &expect![[r#"
            ○   infra-core
            ├┬○   api-routes
            ╰┼○   ui-widgets
             ╰┴─○   integration
        "#]],
    );
}

#[test]
fn an_integration_of_two_stacks_stays_narrow() {
    check(
        &[
            ("a1-parser", true, "main"),
            ("a2-typed-ast", true, "a1-parser"),
            ("a3-parser-api", true, "a2-typed-ast"),
            ("b1-schema", true, "main"),
            ("b2-migrations", true, "b1-schema"),
            ("b3-storage-api", true, "b2-migrations"),
            ("integration", true, "a3-parser-api b3-storage-api"),
        ],
        &expect![[r#"
            ○   a1-parser
            ╰─○   a2-typed-ast
              ╰┬○   a3-parser-api
            ○  │ »b1-schema
            ╰─○│  b2-migrations
              ╰┼○   b3-storage-api
               ╰┴─○   integration
        "#]],
    );
}

#[test]
fn pairwise_integrations_route_without_duplication() {
    check(
        &[
            ("feat-a", true, "main"),
            ("feat-b", true, "main"),
            ("feat-c", true, "main"),
            ("int-ab", true, "feat-a feat-b"),
            ("int-ac", true, "feat-a feat-c"),
            ("int-bc", true, "feat-b feat-c"),
        ],
        &expect![[r#"
            ○┬╮ »feat-a
            ○┼┼╮ »feat-b
            ╰┼○│  int-ab
            ○│ │ »feat-c
            ├┴○│  int-ac
            ╰─○╯  int-bc
        "#]],
    );
}

#[test]
fn unowned_ancestors_render_as_context() {
    check(
        &[("infra-core", false, "main"), ("my-feature", true, "infra-core")],
        &expect![[r#"
            ◌   infra-core
            ╰─○   my-feature
        "#]],
    );
}

#[test]
fn titles_stand_in_for_ids() {
    let mut graph =
        graph(&[("infra-core", false, "main"), ("api-routes", true, "infra-core"), ("ui", true, "api-routes")]);
    titled(&mut graph, "infra-core", "Core infrastructure");
    titled(&mut graph, "ui", "Add the UI");
    let page = Text::graph(&graph).unwrap();
    expect![[r#"
        ◌   Core infrastructure
        ╰─○   api-routes
          ╰─○   Add the UI
    "#]]
    .assert_eq(&page.to_string());
    expect![[r#"
        ◌   [Muted|Core infrastructure] => context:infra-core
        ╰─○   [ChangeId|api-routes] => change:api-routes
          ╰─○   [ChangeId|Add the UI] => change:ui
    "#]]
    .assert_eq(&super::text::markup(&page));
}

#[test]
fn a_pushed_label_is_marked() {
    let page =
        Text::graph(&graph(&[("feat-a", true, ""), ("feat-b", true, ""), ("int", true, "feat-a feat-b")])).unwrap();
    expect![[r#"
        ○─╮ [Muted|»][ChangeId|feat-a] => change:feat-a
        ○ │ [Muted|»][ChangeId|feat-b] => change:feat-b
        ╰─○   [ChangeId|int] => change:int
    "#]]
    .assert_eq(&super::text::markup(&page));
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
        ◌   main
        ├─○   b-stack      not blocking
        │ ├─○   b-stack-b
        │ ╰─○   b-stack-a
        ├┬○   d-right
        ├┼○   c-left
        │╰┴─○   e-join     only you
        ╰─○   a-chore
        ○   b-lone         not blocking
        ○   a-lone
    "#]]
    .assert_eq(&Text::graph(&graph).unwrap().to_string());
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
    expect!["parent cycle involving a"].assert_eq(&format!("{:?}", Text::graph(&graph).unwrap_err()));
}

#[test]
fn home_heads_each_graph_and_says_when_one_is_empty() {
    let home = Home {
        viewer: Identity("alice@example.com".into()),
        last_sync: None,
        inbox: graph(&[]),
        outbox: graph(&[("feat", true, "")]),
        workspaces: Some(graph(&[])),
    };
    let page = Text::home(&home).unwrap();
    expect![[r#"
        Inbox
        nothing waiting on alice@example.com

        Outbox
        ○   feat

        Workspaces
        no changes checked out in a workspace
    "#]]
    .assert_eq(&page.to_string());
    expect!["[Fold { start: 0, end: 1 }, Fold { start: 3, end: 4 }, Fold { start: 6, end: 7 }]"]
        .assert_eq(&format!("{:?}", page.folds));
}

#[test]
fn home_ends_saying_how_long_ago_it_synced_in_the_largest_whole_unit() {
    let footer = |last_sync| {
        let home = Home {
            viewer: Identity("alice@example.com".into()),
            last_sync: Some(last_sync),
            inbox: graph(&[]),
            outbox: graph(&[]),
            workspaces: Some(graph(&[])),
        };
        let full = Text::home(&home).unwrap().to_string();
        let section = Text::home_section(&home, HomeSection::Inbox).unwrap().to_string();
        assert_eq!(full.lines().last(), section.lines().last());
        full.lines().last().unwrap().to_owned()
    };
    let ages = [0, 59, 60, 119, 120, 3599, 3600, 86399, 86400, 172_800];
    let lines: Vec<String> = std::iter::once(footer(LastSync::Never))
        .chain(ages.map(|seconds| format!("{seconds}: {}", footer(LastSync::Ago(Duration::from_secs(seconds))))))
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

#[test]
fn home_headings_fold_their_sections_around_the_graph_folds() {
    let stack = || graph(&[("base", true, ""), ("top", true, "base")]);
    let home = Home {
        viewer: Identity("alice@example.com".into()),
        last_sync: None,
        inbox: stack(),
        outbox: stack(),
        workspaces: Some(stack()),
    };
    let page = Text::home(&home).unwrap();
    expect![[r#"
        Inbox
        ○   base
        ╰─○   top

        Outbox
        ○   base
        ╰─○   top

        Workspaces
        ○   base
        ╰─○   top
    "#]]
    .assert_eq(&page.to_string());
    expect![[r#"
        [Fold { start: 0, end: 2 }, Fold { start: 1, end: 2 }, Fold { start: 4, end: 6 }, Fold { start: 5, end: 6 }, Fold { start: 8, end: 10 }, Fold { start: 9, end: 10 }]
    "#]]
    .assert_eq(&format!("{:?}\n", page.folds));
}

#[test]
fn every_stack_level_folds_in_a_linear_stack() {
    check_folds(
        &[("add-parser", true, "main"), ("parser-tests", true, "add-parser"), ("parser-docs", true, "parser-tests")],
        &expect![[r#"
            ╭   ○   add-parser
            │╭  ╰─○   parser-tests
            ╰╰    ╰─○   parser-docs
        "#]],
    );
}

#[test]
fn only_a_diamonds_root_folds_it() {
    // ui-widgets sits right above integration, but folding it would hide api-routes's child.
    check_folds(
        &[
            ("infra-core", true, "main"),
            ("api-routes", true, "infra-core"),
            ("ui-widgets", true, "infra-core"),
            ("integration", true, "api-routes ui-widgets"),
        ],
        &expect![[r#"
            ╭  ○   infra-core
            │  ├┬○   api-routes
            │  ╰┼○   ui-widgets
            ╰   ╰┴─○   integration
        "#]],
    );
}

#[test]
fn a_web_of_shared_descendants_never_folds() {
    check_folds(
        &[
            ("feat-a", true, "main"),
            ("feat-b", true, "main"),
            ("feat-c", true, "main"),
            ("int-ab", true, "feat-a feat-b"),
            ("int-ac", true, "feat-a feat-c"),
            ("int-bc", true, "feat-b feat-c"),
        ],
        &expect![[r#"
            ○┬╮ »feat-a
            ○┼┼╮ »feat-b
            ╰┼○│  int-ab
            ○│ │ »feat-c
            ├┴○│  int-ac
            ╰─○╯  int-bc
        "#]],
    );
}

#[test]
fn a_self_contained_subtree_folds_under_messy_parents() {
    check_folds(
        &[
            ("base", true, "main"),
            ("l1", true, "base"),
            ("r1", true, "base"),
            ("mid", true, "l1 r1"),
            ("l2", true, "mid"),
            ("r2", true, "mid"),
            ("top", true, "l2 r2"),
        ],
        &expect![[r#"
            ╭   ○   base
            │   ├┬○   l1
            │   ╰┼○   r1
            │╭   ╰┴─○   mid
            ││      ├┬○   l2
            ││      ╰┼○   r2
            ╰╰       ╰┴─○   top
        "#]],
    );
}

#[test]
fn folds_stay_within_their_component() {
    check_folds(
        &[
            ("bump-deps", true, "main"),
            ("docs-typo", true, "main"),
            ("stack-base", true, "main"),
            ("stack-top", true, "stack-base"),
        ],
        &expect![[r#"
               ○   bump-deps
               ○   docs-typo
            ╭  ○   stack-base
            ╰  ╰─○   stack-top
        "#]],
    );
}

#[test]
fn a_wide_fan_out_rails_like_a_tree() {
    check(
        &[
            ("root", true, "main"),
            ("kid-a", true, "root"),
            ("kid-b", true, "root"),
            ("kid-c", true, "root"),
            ("kid-d", true, "root"),
        ],
        &expect![[r#"
            ○   root
            ├─○   kid-a
            ├─○   kid-b
            ├─○   kid-c
            ╰─○   kid-d
        "#]],
    );
}

// TODO-someday(joel): what if the vertical ran to the left of the parents here?
#[test]
fn a_three_parent_integration_merges_once() {
    check(
        &[
            ("feat-a", true, "main"),
            ("feat-b", true, "main"),
            ("feat-c", true, "main"),
            ("integration", true, "feat-a feat-b feat-c"),
        ],
        &expect![[r#"
            ○─╮ »feat-a
            ○─┤ »feat-b
            ○ │ »feat-c
            ╰─○   integration
        "#]],
    );
}

// TODO-someday(joel): transitive parents should be skipped prior to rendering
#[test]
fn a_transitive_parent_spans_levels() {
    check(
        &[("base", true, "main"), ("mid", true, "base"), ("top", true, "base mid")],
        &expect![[r#"
            ○   base
            ├─○   mid
            ╰─┴─○   top
        "#]],
    );
}

#[test]
fn stacked_diamonds_reuse_the_shadow() {
    check(
        &[
            ("base", true, "main"),
            ("l1", true, "base"),
            ("r1", true, "base"),
            ("mid", true, "l1 r1"),
            ("l2", true, "mid"),
            ("r2", true, "mid"),
            ("top", true, "l2 r2"),
        ],
        &expect![[r#"
            ○   base
            ├┬○   l1
            ╰┼○   r1
             ╰┴─○   mid
                ├┬○   l2
                ╰┼○   r2
                 ╰┴─○   top
        "#]],
    );
}

#[test]
fn a_deep_stack_staircases() {
    check(
        &[
            ("s1", true, "main"),
            ("s2", true, "s1"),
            ("s3", true, "s2"),
            ("s4", true, "s3"),
            ("s5", true, "s4"),
            ("s6", true, "s5"),
        ],
        &expect![[r#"
            ○   s1
            ╰─○   s2
              ╰─○   s3
                ╰─○   s4
                  ╰─○   s5
                    ╰─○   s6
        "#]],
    );
}

#[test]
fn a_release_atop_pairwise_integrations() {
    check(
        &[
            ("feat-a", true, "main"),
            ("feat-b", true, "main"),
            ("feat-c", true, "main"),
            ("int-ab", true, "feat-a feat-b"),
            ("int-ac", true, "feat-a feat-c"),
            ("int-bc", true, "feat-b feat-c"),
            ("release", true, "int-ab int-ac int-bc"),
        ],
        &expect![[r#"
            ○┬╮ »feat-a
            ○┼┼╮ »feat-b
            ╰┼○┼╮ »int-ab
            ○│ ││ »feat-c
            ├┴○┼┤ »int-ac
            ╰─○╯│ »int-bc
              ╰─○   release
        "#]],
    );
}

#[test]
fn a_mixed_web_routes_around_its_own_plumbing() {
    check(
        &[
            ("infra", true, "main"),
            ("auth", true, "infra"),
            ("api", true, "infra"),
            ("ui", true, "api"),
            ("search", false, "api auth"),
            ("release", true, "ui search"),
        ],
        &expect![[r#"
            ○   infra
            ├┬○   api
            ││╰┬○   ui
            ╰┼○│  auth
             ╰┴┼◌   search
               ╰┴─○   release
        "#]],
    );
}

// Once a randomized-search counterexample: c01's later edges had to route past the plumbing its
// earlier edges left behind.
#[test]
fn a_dense_thicket_routes_completely() {
    check(
        &[
            ("c00", true, ""),
            ("c01", true, "c00"),
            ("c02", true, "c00"),
            ("c03", true, ""),
            ("c04", true, "c00 c01 c03"),
            ("c05", true, "c00 c04"),
            ("c06", true, "c01 c03"),
            ("c07", true, "c01 c02"),
            ("c08", true, ""),
            ("c09", true, "c00 c04 c06"),
        ],
        &expect![[r#"
            ○──┬──┬─╮ »c00
            ├┬○┼─┬┼╮│ »c01
            ╰┼○│ ││││ »c02
             ╰┴┼○││││ »c07
            ○  │ ││││ »c03
            ├──┴○┴┼┼┤ »c04
            │   ╰─○││ »c05
            ╰───○──╯│ »c06
                ╰─○─╯ »c09
            ○   c08
        "#]],
    );
}

#[test]
fn home_section_tabs_count_selected_changes_and_mute_empty_sections() {
    let home = Home {
        viewer: Identity("alice@example.com".into()),
        last_sync: None,
        inbox: graph(&[]),
        outbox: graph(&[("base", false, ""), ("top", true, "base"), ("side", true, "")]),
        workspaces: Some(graph(&[("top", true, "")])),
    };
    let page = Text::home_section(&home, HomeSection::Outbox).unwrap();
    expect![[r#"
        [Muted| ╭─────────┬──────────┬──────────────╮]
        [Muted| │][Muted>home:Inbox| inbox 0 ][Muted|│][Heading>home:Outbox| outbox 2 ][Muted|│][>home:Workspaces| workspaces 1 ][Muted|│]
        [Muted|─┴─────────┘          └──────────────┴─]

        ◌   [Muted|base] => context:base
        ╰─○   [ChangeId|top] => change:top
        ○   [ChangeId|side] => change:side
    "#]]
    .assert_eq(&super::text::markup(&page));
    expect!["[Fold { start: 4, end: 5 }]"].assert_eq(&format!("{:?}", page.folds));
}

#[test]
fn home_without_workspaces_has_no_section_for_them() {
    let home = Home {
        viewer: Identity("alice@example.com".into()),
        last_sync: None,
        inbox: graph(&[]),
        outbox: graph(&[("top", true, "")]),
        workspaces: None,
    };
    expect![[r#"
        Inbox
        nothing waiting on alice@example.com

        Outbox
        ○   top
    "#]]
    .assert_eq(&Text::home(&home).unwrap().to_string());
    expect![[r#"
         ╭─────────┬──────────╮
         │ inbox 0 │ outbox 1 │
        ─┴─────────┘          └─

        ○   top
    "#]]
    .assert_eq(&Text::home_section(&home, HomeSection::Outbox).unwrap().to_string());
    expect!["Err(home has no workspaces here)"]
        .assert_eq(&format!("{:?}", Text::home_section(&home, HomeSection::Workspaces).map(drop)));
}

#[test]
fn owned_changes_show_next_step_in_column_past_widest_label() {
    let mut graph = graph(&[("base", false, ""), ("top", true, "base"), ("side", true, ""), ("root", true, "")]);
    let land = NextStep::Land { into: "main".parse().unwrap() };
    detailed(&mut graph, "top", HomeStatus::Owned { next_step: land });
    detailed(&mut graph, "side", HomeStatus::Owned { next_step: NextStep::AddOwners });
    titled(&mut graph, "side", "A longer title");
    let page = Text::graph(&graph).unwrap();
    expect![[r#"
        ◌   base
        ╰─○   top           land into main
        ○   root
        ○   A longer title  add owners
    "#]]
    .assert_eq(&page.to_string());
    expect![[r#"
        ◌   [Muted|base] => context:base
        ╰─○   [ChangeId|top]           [Accent|land into] [ChangeId>change:main|main] => change:top
        ○   [ChangeId|root] => change:root
        ○   [ChangeId|A longer title]  [Accent|add owners] => change:side
    "#]]
    .assert_eq(&super::text::markup(&page));
}

#[test]
fn blocked_change_keeps_its_tag_on_next_step() {
    let mut graph = graph(&[("stuck", true, "")]);
    let files = nonempty_collections::NEBTreeSet::new("a.txt".parse().unwrap());
    detailed(&mut graph, "stuck", HomeStatus::Owned { next_step: NextStep::ResolveConflicts { files } });
    graph.nodes.get_mut(&key("stuck")).unwrap().blocked = true;
    expect![[r#"
        ○   [Blocked|stuck]  [Blocked|resolve conflicts in a.txt] => change:stuck
    "#]]
    .assert_eq(&super::text::markup(&Text::graph(&graph).unwrap()));
}

#[test]
fn crs_follow_the_status_or_stand_alone() {
    let mut graph = graph(&[("both", true, ""), ("alone", true, ""), ("several", true, "")]);
    let files = NonZeroUsize::new(2).unwrap();
    detailed(&mut graph, "both", HomeDetail { status: Some(HomeStatus::Review { files }), crs: 1, urgency: None });
    detailed(&mut graph, "alone", HomeDetail { status: None, crs: 1, urgency: None });
    detailed(&mut graph, "several", HomeDetail { status: None, crs: 3, urgency: None });
    expect![[r#"
        ○   [ChangeId|alone]    [Muted|1 CR] => change:alone
        ○   [ChangeId|both]     [Muted|2 files][Muted| · ][Muted|1 CR] => change:both
        ○   [ChangeId|several]  [Muted|3 CRs] => change:several
    "#]]
    .assert_eq(&super::text::markup(&Text::graph(&graph).unwrap()));
}

#[test]
fn changes_to_review_show_what_is_left() {
    let mut graph = graph(&[("one", true, ""), ("several", true, "one"), ("read", true, "")]);
    detailed(&mut graph, "one", HomeStatus::Review { files: NonZeroUsize::new(1).unwrap() });
    detailed(&mut graph, "several", HomeStatus::Review { files: NonZeroUsize::new(12).unwrap() });
    detailed(&mut graph, "read", HomeStatus::Endorse);
    expect![[r#"
        ○   [ChangeId|one]        [Muted|1 file] => change:one
        ╰─○   [ChangeId|several]  [Muted|12 files] => change:several
        ○   [ChangeId|read]       [Muted|endorse] => change:read
    "#]]
    .assert_eq(&super::text::markup(&Text::graph(&graph).unwrap()));
}

#[test]
fn workspaces_show_where_they_are_and_whether_uncommitted() {
    let mut graph = graph(&[("clean", true, ""), ("dirty", true, "")]);
    detailed(&mut graph, "clean", HomeStatus::Workspace { path: "repo-clean".into(), state: WorkspaceState::Clean });
    detailed(
        &mut graph,
        "dirty",
        HomeStatus::Workspace { path: "/elsewhere/dirty".into(), state: WorkspaceState::Uncommitted },
    );
    expect![[r#"
        ○   [ChangeId|clean]  [Muted|repo-clean] => change:clean
        ○   [ChangeId|dirty]  [Muted|/elsewhere/dirty] [Modified|uncommitted] => change:dirty
    "#]]
    .assert_eq(&super::text::markup(&Text::graph(&graph).unwrap()));
}

#[test]
fn long_title_is_cut_short_by_characters() {
    let mut graph = graph(&[("long", true, ""), ("short", true, "")]);
    titled(&mut graph, "long", &"é".repeat(60));
    detailed(&mut graph, "long", HomeStatus::Owned { next_step: NextStep::AddCode });
    detailed(&mut graph, "short", HomeStatus::Owned { next_step: NextStep::AddCode });
    expect![[r#"
        ○   ééééééééééééééééééééééééééééééééééééééééééééééé…  add code
        ○   short                                             add code
    "#]]
    .assert_eq(&Text::graph(&graph).unwrap().to_string());
}
