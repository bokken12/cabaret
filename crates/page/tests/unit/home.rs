use std::{fmt::Write as _, num::NonZeroUsize, time::Duration};

use cabaret_page::{
    Home, HomeDetail, HomeGraph, HomeKey, HomeNode, HomeSection, HomeStatus, HomeTree, LastSync, NextStep, Urgency,
    WorkspaceState,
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

fn check(nodes: &[(&str, bool, &str)], expect: &Expect) { expect.assert_eq(&graph(nodes).text().unwrap()); }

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
    let page = graph.text().unwrap();
    expect![[r#"
        ◌   Core infrastructure
        ╰─○   api-routes
          ╰─○   Add the UI
    "#]]
    .assert_eq(&page);
}

#[test]
fn a_pushed_label_is_marked() {
    let page = graph(&[("feat-a", true, ""), ("feat-b", true, ""), ("int", true, "feat-a feat-b")]).text().unwrap();
    expect![[r#"
        ○─╮ »feat-a
        ○ │ »feat-b
        ╰─○   int
    "#]]
    .assert_eq(&page);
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
        ├─○   b-stack
        │ ├─○   b-stack-b
        │ ╰─○   b-stack-a
        ├┬○   d-right
        ├┼○   c-left
        │╰┴─○   e-join
        ╰─○   a-chore
        ○   b-lone
        ○   a-lone
    "#]]
    .assert_eq(&graph.text().unwrap());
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
    expect!["parent cycle involving a"].assert_eq(&format!("{:?}", graph.text().unwrap_err()));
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
    let page = home.text().unwrap();
    expect![[r#"
        Inbox
        nothing waiting on alice@example.com

        Outbox
        ○   feat

        Workspaces
        no changes checked out in a workspace
    "#]]
    .assert_eq(&page);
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
        home.text().unwrap().lines().last().unwrap().to_owned()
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
    .assert_eq(&home.text().unwrap());
    expect!["Err(home has no workspaces here)"]
        .assert_eq(&format!("{:?}", home.graph(HomeSection::Workspaces).map(drop)));
}

#[test]
fn owned_changes_show_next_step_in_column_past_widest_label() {
    let mut graph = graph(&[("base", false, ""), ("top", true, "base"), ("side", true, ""), ("root", true, "")]);
    let land = NextStep::Land { into: "main".parse().unwrap() };
    detailed(&mut graph, "top", HomeStatus::Owned { next_step: land });
    detailed(&mut graph, "side", HomeStatus::Owned { next_step: NextStep::AddOwners });
    titled(&mut graph, "side", "A longer title");
    let page = graph.text().unwrap();
    expect![[r#"
        ◌   base
        ╰─○   top           land into main
        ○   root
        ○   A longer title  add owners
    "#]]
    .assert_eq(&page);
}

#[test]
fn crs_follow_the_status_or_stand_alone() {
    let mut graph = graph(&[("both", true, ""), ("alone", true, ""), ("several", true, "")]);
    let files = NonZeroUsize::new(2).unwrap();
    detailed(&mut graph, "both", HomeDetail { status: Some(HomeStatus::Review { files }), crs: 1, urgency: None });
    detailed(&mut graph, "alone", HomeDetail { status: None, crs: 1, urgency: None });
    detailed(&mut graph, "several", HomeDetail { status: None, crs: 3, urgency: None });
    expect![[r#"
        ○   alone    1 CR
        ○   both     2 files · 1 CR
        ○   several  3 CRs
    "#]]
    .assert_eq(&graph.text().unwrap());
}

#[test]
fn changes_to_review_show_what_is_left() {
    let mut graph = graph(&[("one", true, ""), ("several", true, "one"), ("read", true, "")]);
    detailed(&mut graph, "one", HomeStatus::Review { files: NonZeroUsize::new(1).unwrap() });
    detailed(&mut graph, "several", HomeStatus::Review { files: NonZeroUsize::new(12).unwrap() });
    detailed(&mut graph, "read", HomeStatus::Endorse);
    expect![[r#"
        ○   one        1 file
        ╰─○   several  12 files
        ○   read       endorse
    "#]]
    .assert_eq(&graph.text().unwrap());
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
        ○   clean  repo-clean
        ○   dirty  /elsewhere/dirty uncommitted
    "#]]
    .assert_eq(&graph.text().unwrap());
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
    .assert_eq(&graph.text().unwrap());
}
