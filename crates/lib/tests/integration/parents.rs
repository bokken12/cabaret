use std::collections::BTreeSet;

use cabaret_lib::{ChangeId, safeguard::SafeguardKind};
use expect_test::expect;
use nonempty_collections::{NEBTreeSet, nebts};

use super::fixture::{Fixture, alice, bob, id, scene, short_id, shown};

fn add_parent(fixture: &Fixture, change: &str, parent: &str, allow: &BTreeSet<SafeguardKind>) -> String {
    shown(fixture.cabaret.add_parent(&id(change), &id(parent), allow))
}

fn remove_parent(fixture: &Fixture, change: &str, parent: &str, allow: &BTreeSet<SafeguardKind>) -> String {
    shown(fixture.cabaret.remove_parent(&id(change), &id(parent), allow))
}

#[test]
fn unlogged_branch_is_root() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("unlogged", "main");
    let snapshot = fixture.snapshot("unlogged");
    expect!["{}"].assert_eq(&format!("{:?}", snapshot.parents));
}

#[test]
fn default_change_has_no_parents() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    expect!["{}"].assert_eq(&format!("{:?}", fixture.snapshot("main").parents));
}

#[test]
fn archived_parent_stays_until_fixed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.archive("parent");
    expect![[r#"{"parent"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

#[test]
fn ancestor_of_parent_refuses_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    expect!["refused: its parents need fixing, to “parent”"].assert_eq(&add_parent(
        &fixture,
        "child",
        "main",
        &BTreeSet::new(),
    ));
    let allow = BTreeSet::from([SafeguardKind::UnfixedParents]);
    expect!["done"].assert_eq(&add_parent(&fixture, "child", "main", &allow));
    expect![[r#"{"main", "parent"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

#[test]
fn fix_replaces_archived_parent_with_grandparents() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.archive("parent");
    fixture.cabaret.fix_parents(&id("child"), &BTreeSet::new()).unwrap();
    expect![[r#"{"main"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

#[test]
fn fix_drops_ancestor_of_other_parent() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    let allow = BTreeSet::from([SafeguardKind::UnfixedParents]);
    expect!["done"].assert_eq(&add_parent(&fixture, "child", "main", &allow));
    fixture.cabaret.fix_parents(&id("child"), &BTreeSet::new()).unwrap();
    expect![[r#"{"parent"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

fn fix_parents(fixture: &Fixture, change: &str, allow: &BTreeSet<SafeguardKind>) -> String {
    shown(fixture.cabaret.fix_parents(&id(change), allow))
}

#[test]
fn fix_past_unlanded_parent_refuses_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.commit("parent", &[("parent.txt", "parent\n")]);
    fixture.create("child", "parent", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.archive("parent");
    expect!["refused: its diff would take in the work of “parent”"].assert_eq(&fix_parents(
        &fixture,
        "child",
        &BTreeSet::new(),
    ));
    expect![[r#"
        child 2aee3be4
          parents parent
          owners alice@example.com
          title child
          base parent
          diff +child.txt
    "#]]
    .assert_eq(&fixture.show("child"));
    expect!["done"].assert_eq(&fix_parents(&fixture, "child", &BTreeSet::from([SafeguardKind::BaseMoves])));
    expect![[r#"
        child 2aee3be4
          parents main
          owners alice@example.com
          title child
          base main
          diff +child.txt +parent.txt
    "#]]
    .assert_eq(&fixture.show("child"));
}

#[test]
fn fix_past_landed_parent_keeps_base() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.commit("parent", &[("parent.txt", "parent\n")]);
    fixture.create("child", "parent", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.commit("main", &[("main.txt", "main\n")]);
    fixture.mark_all("parent");
    fixture.endorse("parent");
    fixture.cabaret.land(&id("parent"), &BTreeSet::new()).unwrap();
    expect!["done"].assert_eq(&fix_parents(&fixture, "child", &BTreeSet::new()));
    expect![[r#"
        child
          parents main
          owners alice@example.com
          title child
          base 1fe3e313
          diff +child.txt
    "#]]
    .assert_eq(&fixture.describe("child"));
}

/// `zeta` is on `birch`, a root, and on `apple`, whose place among its parents differs from that of `main`.
#[test]
fn base_stays_however_fixing_orders_parents() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("apple", "main", &alice());
    fixture.commit("apple", &[("apple.txt", "apple\n")]);
    fixture.branch("birch", "main");
    fixture.commit("birch", &[("birch.txt", "birch\n")]);
    fixture.cabaret.create(&id("zeta"), "zeta", &nebts![id("apple"), id("birch")], &alice(), &short_id()).unwrap();
    fixture.commit("zeta", &[("zeta.txt", "zeta\n")]);
    fixture.mark_all("apple");
    fixture.endorse("apple");
    expect!["done"].assert_eq(&shown(fixture.cabaret.land(&id("apple"), &BTreeSet::new()).map(|_| ())));
    expect![[r#"
        zeta
          parents birch main
          owners alice@example.com
          title zeta
          base 96fa4f32
          diff +zeta.txt
    "#]]
    .assert_eq(&fixture.describe("zeta"));
}

/// Neither `left` nor `right`, merged into `main` and `child` apart, contains the other.
#[test]
fn base_holds_all_that_parent_and_change_both_merged() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    for side in ["left", "right"] {
        fixture.create(side, "main", &alice());
        fixture.commit(side, &[(side, "new\n")]);
    }
    fixture.create("child", "main", &alice());
    for merged in ["main", "child"] {
        fixture.merge(merged, "left", &[]);
        fixture.merge(merged, "right", &[]);
    }
    fixture.commit("child", &[("child.txt", "child\n")]);
    expect![[r#"
        child
          parents main
          owners alice@example.com
          title child
          base 72469ab3
          diff +child.txt
    "#]]
    .assert_eq(&fixture.describe("child"));
}

/// `join`, all reviewed, on `left` and `right`, both ready to land.
fn join() -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    for side in ["left", "right"] {
        fixture.create(side, "main", &alice());
        fixture.commit(side, &[(side, "new\n")]);
        fixture.mark_all(side);
        fixture.endorse(side);
    }
    fixture.cabaret.create(&id("join"), "join", &nebts![id("left"), id("right")], &alice(), &short_id()).unwrap();
    fixture.commit("join", &[("join.txt", "join\n")]);
    fixture.mark_all("join");
    fixture.endorse("join");
    fixture
}

/// The parents, diff and next step of `join`, which is to review it whenever a file is unread.
fn joined(fixture: &Fixture) -> String {
    let (shown, page) = (fixture.describe("join"), fixture.cabaret.show_text(&id("join")).unwrap().to_string());
    let kept = |line: &&str| ["  parents ", "  diff ", "Next step: "].iter().any(|kept| line.starts_with(kept));
    let lines: Vec<&str> = shown.lines().chain(page.lines()).filter(kept).map(str::trim_start).collect();
    lines.join("\n") + "\n"
}

fn land(fixture: &Fixture, change: &str) {
    expect!["done"].assert_eq(&shown(fixture.cabaret.land(&id(change), &BTreeSet::new()).map(|_| ())));
}

#[test]
fn join_keeps_base_as_parents_land() {
    let fixture = join();
    expect![[r#"
        parents left right
        diff +join.txt
        Next step: [^] land parents left, right
    "#]]
    .assert_eq(&joined(&fixture));
    land(&fixture, "left");
    expect![[r#"
        parents main right
        diff +join.txt
        Next step: [!r] rebase onto main
    "#]]
    .assert_eq(&joined(&fixture));
    land(&fixture, "right");
    expect![[r#"
        parents main
        diff +join.txt
        Next step: [!r] rebase onto main
    "#]]
    .assert_eq(&joined(&fixture));
}

/// `join` is on `main` besides `right` for only as long as `right` lacks the land of `left`.
#[test]
fn join_leaves_trunk_once_other_parent_catches_up() {
    let fixture = join();
    let rebase = |change: &str| fixture.cabaret.rebase(&id(change), None, &BTreeSet::new()).unwrap();
    land(&fixture, "left");
    rebase("join");
    expect![[r#"
        parents main right
        diff +join.txt
        Next step: [^] land parents right
    "#]]
    .assert_eq(&joined(&fixture));
    rebase("right");
    expect![[r#"
        parents main right
        diff +join.txt
        Next step: [!pf] fix parents
    "#]]
    .assert_eq(&joined(&fixture));
    expect!["done"].assert_eq(&fix_parents(&fixture, "join", &BTreeSet::new()));
    expect![[r#"
        parents right
        diff +join.txt
        Next step: [!r] rebase onto right
    "#]]
    .assert_eq(&joined(&fixture));
    land(&fixture, "right");
    expect![[r#"
        parents main
        diff +join.txt
        Next step: [!r] rebase onto main
    "#]]
    .assert_eq(&joined(&fixture));
}

#[test]
fn children_are_open_changes_with_it_as_parent() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.create("sibling", "main", &alice());
    fixture.archive("parent");
    let children = |change: &str| format!("{:?}", fixture.cabaret.children(&id(change)).unwrap());
    expect![[r#"{"sibling"}"#]].assert_eq(&children("main"));
    expect![[r#"{"child"}"#]].assert_eq(&children("parent"));
}

#[test]
fn created_parent_sits_between_child_and_its_parents() {
    let fixture = Fixture::new();
    fixture.root("main", &[("a", "1")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("b", "2")]);
    fixture.commit("main", &[("c", "3")]);
    fixture.cabaret.create_parent(&id("parent"), "parent", &id("child"), &alice(), &short_id()).unwrap();
    let parent = fixture.snapshot("parent");
    expect![[r#"{"main"}"#]].assert_eq(&format!("{:?}", parent.parents));
    expect![[r#"{Identity("alice@example.com")}"#]].assert_eq(&format!("{:?}", parent.owners));
    assert_eq!(parent.tip, fixture.tip("main"));
    expect![[r#"{"parent"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
    expect![[r#"
        child 26fb68bb
          parents parent
          owners alice@example.com
          title child
          base c2ab6603
          diff +b
    "#]]
    .assert_eq(&fixture.show("child"));
}

#[test]
fn created_parent_requires_base() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let error = fixture.cabaret.create_parent(&id("parent"), "parent", &id("main"), &alice(), &short_id()).unwrap_err();
    expect!["main has no base to create a parent from"].assert_eq(&format!("{error:?}"));
}

#[test]
fn created_on_several_parents_starts_at_their_merge() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("left", "main", &alice());
    fixture.commit("left", &[("left.txt", "left\n")]);
    fixture.create("right", "main", &alice());
    fixture.commit("right", &[("right.txt", "right\n")]);
    fixture.cabaret.create(&id("join"), "join", &nebts![id("left"), id("right")], &alice(), &short_id()).unwrap();
    expect![[r#"
        join
          parents left right
          owners alice@example.com
          title join
          base 6b563476
          diff (empty)
    "#]]
    .assert_eq(&fixture.describe("join"));
}

#[test]
fn created_on_conflicting_parents_carries_the_conflict() {
    let fixture = Fixture::new();
    fixture.root("main", &[("file.txt", "original\n")]);
    fixture.create("left", "main", &alice());
    fixture.commit("left", &[("file.txt", "left\n")]);
    fixture.create("right", "main", &alice());
    fixture.commit("right", &[("file.txt", "right\n")]);
    fixture.cabaret.create(&id("join"), "join", &nebts![id("left"), id("right")], &alice(), &short_id()).unwrap();
    expect![[r#"
        join
          parents left right
          owners alice@example.com
          title join
          base f5ab28a2
          diff (empty)
    "#]]
    .assert_eq(&fixture.describe("join"));
    let tip = fixture.tip("join");
    expect![[r#"
        <<<<<<< join
        left
        ||||||| base
        original
        =======
        right
        >>>>>>> right
    "#]]
    .assert_eq(&fixture.text(tip, "file.txt").unwrap());
}

#[test]
fn cycle_refuses() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    expect!["error: child descends from parent, so it cannot be its parent"].assert_eq(&add_parent(
        &fixture,
        "parent",
        "child",
        &BTreeSet::new(),
    ));
    expect!["error: parent cannot be its own parent"].assert_eq(&add_parent(
        &fixture,
        "parent",
        "parent",
        &BTreeSet::new(),
    ));
}

#[test]
fn archived_parent_refuses_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("done", "main", &alice());
    fixture.create("change", "main", &alice());
    fixture.archive("done");
    expect!["refused: its parents need fixing, to main"].assert_eq(&add_parent(
        &fixture,
        "change",
        "done",
        &BTreeSet::new(),
    ));
    let allow = BTreeSet::from([SafeguardKind::UnfixedParents]);
    expect!["done"].assert_eq(&add_parent(&fixture, "change", "done", &allow));
}

#[test]
fn unrelated_root_shares_no_ancestor() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("change", "main", &alice());
    fixture.root("other", &[("other.txt", "other\n")]);
    expect!["refused: main, other share no ancestor, so it could never land"].assert_eq(&add_parent(
        &fixture,
        "change",
        "other",
        &BTreeSet::new(),
    ));
}

#[test]
fn removal_moving_base_refuses_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &bob());
    fixture.commit("parent", &[("parent.txt", "parent\n")]);
    let unfixed = BTreeSet::from([SafeguardKind::ShortId, SafeguardKind::UnfixedParents]);
    fixture.cabaret.create(&id("child"), "child", &nebts![id("parent"), id("main")], &alice(), &unfixed).unwrap();
    fixture.commit("child", &[("child.txt", "child\n")]);
    expect!["refused: its diff would take in the work of “parent”"].assert_eq(&remove_parent(
        &fixture,
        "child",
        "parent",
        &BTreeSet::new(),
    ));
    let allow = BTreeSet::from([SafeguardKind::BaseMoves]);
    expect!["done"].assert_eq(&remove_parent(&fixture, "child", "parent", &allow));
    expect![[r#"{"main"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

fn set_parents(
    fixture: &Fixture,
    change: &str,
    parents: &NEBTreeSet<ChangeId>,
    allow: &BTreeSet<SafeguardKind>,
) -> String {
    shown(fixture.cabaret.set_parents(&id(change), parents, allow))
}

/// `left` and `right`, on `main` with a file each, and `child` on `left`.
fn siblings() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    for (change, parent) in [("left", "main"), ("right", "main"), ("child", "left")] {
        fixture.create(change, parent, &alice());
        fixture.commit(change, &[(&format!("{change}.txt"), "text\n")]);
    }
    fixture
}

#[test]
fn set_adds_what_is_missing() {
    let fixture = siblings();
    fixture.create("both", "left", &alice());
    expect!["done"].assert_eq(&set_parents(&fixture, "both", &nebts![id("left"), id("right")], &BTreeSet::new()));
    expect![[r#"{"left", "right"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("both").parents));
}

/// Adding `middle` alone would refuse, as `child` would be on both it and its parent.
#[test]
fn set_judges_only_the_parents_it_leaves() {
    let fixture = siblings();
    fixture.create("middle", "left", &alice());
    expect!["refused: its parents need fixing, to “middle”"].assert_eq(&add_parent(
        &fixture,
        "child",
        "middle",
        &BTreeSet::new(),
    ));
    expect!["done"].assert_eq(&set_parents(&fixture, "child", &nebts![id("middle")], &BTreeSet::new()));
    expect![[r#"{"middle"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

#[test]
fn set_moving_base_refuses_unless_allowed() {
    let fixture = siblings();
    let right = nebts![id("right")];
    expect!["refused: its diff would take in the work of “left”"].assert_eq(&set_parents(
        &fixture,
        "child",
        &right,
        &BTreeSet::new(),
    ));
    expect![[r#"{"left"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
    let allow = BTreeSet::from([SafeguardKind::BaseMoves]);
    expect!["done"].assert_eq(&set_parents(&fixture, "child", &right, &allow));
    expect![[r#"
        child
          parents right
          owners alice@example.com
          title child
          base main
          diff +child.txt +left.txt
    "#]]
    .assert_eq(&fixture.describe("child"));
}

#[test]
fn set_refuses_what_adding_does() {
    let fixture = siblings();
    fixture.branch("other", "main");
    fixture.create("done", "main", &alice());
    fixture.archive("done");
    let set = |change: &str, parents| set_parents(&fixture, change, &parents, &BTreeSet::new());
    let refusals = [
        set("left", nebts![id("left")]),
        set("left", nebts![id("child")]),
        set("right", nebts![id("done")]),
        set("right", nebts![id("main"), id("other")]),
    ];
    expect![[r#"
        error: left cannot be its own parent
        error: child descends from left, so it cannot be its parent
        refused: its parents need fixing, to main
        refused: main, other share no ancestor, so it could never land"#]]
    .assert_eq(&refusals.join("\n"));
}

/// Every device writes it for itself, so not a byte of it may change.
#[test]
fn base_on_two_parents_is_same_commit_everywhere() {
    let fixture = Fixture::new();
    fixture.root("main", &[("main.txt", "main\n")]);
    fixture.create("left", "main", &alice());
    fixture.commit("left", &[("left.txt", "left\n")]);
    fixture.create("right", "main", &alice());
    fixture.commit("right", &[("right.txt", "right\n")]);
    fixture.create("join", "left", &alice());
    fixture.cabaret.add_parent(&id("join"), &id("right"), &BTreeSet::new()).unwrap();
    fixture.cabaret.rebase(&id("join"), None, &BTreeSet::new()).unwrap();
    expect!["6b3291e0cd6d92944bb0a0755f2a6d71805990f9"]
        .assert_eq(&fixture.cabaret.base(&id("join")).unwrap().to_string());
}

#[test]
fn joins_come_after_every_parent_and_land_once_left_with_one() {
    let fixture = scene();
    let changes = ["fork-join", "fork-right", "fork-left", "fork-base", "single"].map(id);
    let order = fixture.cabaret.parents_first(changes.clone().into()).unwrap();
    expect![[r#"["fork-base", "single", "fork-left", "fork-right", "fork-join"]"#]].assert_eq(&format!("{order:?}"));

    let mut left = BTreeSet::from(changes);
    let mut landed = Vec::new();
    let allow = BTreeSet::from([
        SafeguardKind::FewOwners,
        SafeguardKind::NonOwner,
        SafeguardKind::ParentUnreviewed,
        SafeguardKind::Unendorsed,
        SafeguardKind::Unreviewed,
    ]);
    while let Some(changes) = NEBTreeSet::try_from_set(left.clone()) {
        let next = fixture.cabaret.next_to_land(&changes).unwrap();
        let landing = fixture.cabaret.land(&next, &allow).unwrap();
        landed.push(landing.report(&next));
        left.remove(&next);
    }
    expect![[r#"
        landed fork-right into fork-base
        landed fork-left into fork-base
        landed fork-join into fork-base
        landed single into main
        landed fork-base into main"#]]
    .assert_eq(&landed.join("\n"));
}
