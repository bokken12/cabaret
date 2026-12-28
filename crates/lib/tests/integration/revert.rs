//! Reverting: a new change undoing what another brought, on whatever has that work now.

use std::collections::BTreeSet;

use cabaret_lib::safeguard::SafeguardKind;
use expect_test::expect;

use super::fixture::{Fixture, alice, id, landed_into, outcome, short_id};

fn land(fixture: &Fixture, change: &str) {
    let allow = BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::Unendorsed, SafeguardKind::ParentUnreviewed]);
    landed_into(fixture.cabaret.land(&id(change), &allow).unwrap());
}

fn revert(fixture: &Fixture, revert: &str, change: &str) -> String {
    outcome(fixture.cabaret.revert(&id(revert), &id(change), &alice(), &short_id()), |conflicts| {
        let files: Vec<String> = conflicts.iter().map(ToString::to_string).collect();
        format!("conflicts [{}]", files.join(" "))
    })
}

/// `change` as described, but for the commit it says it undoes the land of.
fn describe(fixture: &Fixture, change: &str, landed: &str) -> String {
    let commit = fixture.snapshot(landed).landed.unwrap();
    fixture.describe(change).replace(&commit.to_string(), "<landed>")
}

/// `child` has edited, added and removed a file, and landed in `main`, which has moved on since.
fn landed() -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("edited.txt", "one\ntwo\nthree\n"), ("removed.txt", "removed\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("edited.txt", "ONE\ntwo\nthree\n"), ("added.txt", "added\n")]);
    fixture.remove("child", &["removed.txt"]);
    fixture.commit("main", &[("before.txt", "before\n")]);
    land(&fixture, "child");
    fixture.commit("main", &[("after.txt", "after\n"), ("edited.txt", "ONE\ntwo\nTHREE\n")]);
    fixture
}

#[test]
fn undoes_only_what_the_change_brought() {
    let fixture = landed();
    expect!["conflicts []"].assert_eq(&revert(&fixture, "undo", "child"));
    expect![[r#"
        undo
          parents main
          owners alice@example.com
          title Revert "child"
          description Undoes child, landed as <landed>.

          base main
          diff -added.txt ~edited.txt +removed.txt
    "#]]
    .assert_eq(&describe(&fixture, "undo", "child"));
    expect![[r#"
        one
        two
        THREE
    "#]]
    .assert_eq(&fixture.text(fixture.tip("undo"), "edited.txt").unwrap());
}

#[test]
fn revert_of_a_revert_brings_the_change_back() {
    let fixture = landed();
    let tree = |change: &str| {
        ["added.txt", "after.txt", "before.txt", "edited.txt", "removed.txt"]
            .map(|path| fixture.text(fixture.tip(change), path))
    };
    let before = tree("main");
    revert(&fixture, "undo", "child");
    land(&fixture, "undo");
    assert_ne!(tree("main"), before);
    expect!["conflicts []"].assert_eq(&revert(&fixture, "redo", "undo"));
    assert_eq!(tree("redo"), before);
    expect![[r#"Revert "Revert "child"""#]].assert_eq(&fixture.snapshot("redo").title.unwrap());
}

#[test]
fn conflicts_with_later_work_are_left_to_resolve() {
    let fixture = landed();
    fixture.commit("main", &[("edited.txt", "uno\ntwo\nthree\n")]);
    expect!["conflicts [edited.txt]"].assert_eq(&revert(&fixture, "undo", "child"));
    expect![[r#"
        <<<<<<< undo
        uno
        ||||||| child
        ONE
        =======
        one
        >>>>>>> before child
        two
        three
    "#]]
    .assert_eq(&fixture.text(fixture.tip("undo"), "edited.txt").unwrap());
}

#[test]
fn follows_the_work_through_what_it_landed_into() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.commit("parent", &[("parent.txt", "parent\n")]);
    fixture.create("child", "parent", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    land(&fixture, "child");
    land(&fixture, "parent");
    expect!["conflicts []"].assert_eq(&revert(&fixture, "undo", "child"));
    expect![[r#"
        undo
          parents main
          owners alice@example.com
          title Revert "child"
          description Undoes child, landed as <landed>.

          base main
          diff -child.txt
    "#]]
    .assert_eq(&describe(&fixture, "undo", "child"));
}

#[test]
fn undoes_the_latest_land_of_a_change_landed_twice() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.cabaret.set_permanent(&id("child"), true, &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("first.txt", "first\n")]);
    land(&fixture, "child");
    fixture.commit("child", &[("second.txt", "second\n")]);
    land(&fixture, "child");
    expect!["conflicts []"].assert_eq(&revert(&fixture, "undo", "child"));
    expect![[r#"
        undo
          parents main
          owners alice@example.com
          title Revert "child"
          description Undoes child, landed as <landed>.

          base main
          diff -second.txt
    "#]]
    .assert_eq(&describe(&fixture, "undo", "child"));
}

#[test]
fn unlanded_change_is_undone_by_a_child() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("shared.txt", "shared\n")]);
    fixture.create("open", "main", &alice());
    fixture.commit("open", &[("open.txt", "open\n"), ("shared.txt", "edited\n")]);
    fixture.commit("main", &[("later.txt", "later\n")]);
    expect!["conflicts []"].assert_eq(&revert(&fixture, "undo", "open"));
    let tip = fixture.tip("open").to_string();
    expect![[r#"
        undo
          parents open
          owners alice@example.com
          title Revert "open"
          description Undoes open, as of <open>.

          base open
          diff -open.txt ~shared.txt
    "#]]
    .assert_eq(&fixture.describe("undo").replace(&tip, "<open>"));
    expect![[r#"
        shared
    "#]]
    .assert_eq(&fixture.text(fixture.tip("undo"), "shared.txt").unwrap());
}

#[test]
fn change_archived_unlanded_is_refused() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("dropped", "main", &alice());
    fixture.commit("dropped", &[("dropped.txt", "dropped\n")]);
    fixture.archive("dropped");
    expect!["error: dropped is archived"].assert_eq(&revert(&fixture, "undo", "dropped"));
}

#[test]
fn title_is_not_held_to_the_length_of_one_given() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.cabaret.set_title(&id("child"), Some("a".repeat(60)), &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("child.txt", "child\n")]);
    land(&fixture, "child");
    expect!["conflicts []"].assert_eq(&revert(&fixture, "undo", "child"));
}

#[test]
fn nothing_to_undo_is_refused() {
    let fixture = landed();
    fixture.create("open", "main", &alice());
    expect!["error: nothing open brought is left to revert"].assert_eq(&revert(&fixture, "undo", "open"));
    revert(&fixture, "undo", "child");
    expect!["error: undo already exists"].assert_eq(&revert(&fixture, "undo", "child"));
    land(&fixture, "undo");
    expect!["error: nothing child brought is left to revert"].assert_eq(&revert(&fixture, "again", "child"));
    assert_eq!(fixture.branch_tip("again"), None);
}
