//! Creating a change claims its id: an id already in use, whether by a cabaret change or a plain
//! git branch, is refused rather than silently reused.

use std::collections::BTreeSet;

use cabaret_lib::{ChangeId, Place, safeguard::SafeguardKind};
use expect_test::expect;
use nonempty_collections::{NEBTreeSet, nebts};

use super::fixture::{Fixture, alice, bob, id, short_id};

#[test]
fn creating_an_existing_change_is_refused() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("a", "1")]);
    let tip = fixture.tip("child");
    let error = fixture.cabaret.create(&id("child"), "child", &nebts![id("main")], &bob(), &short_id()).unwrap_err();
    expect!["child already exists"].assert_eq(&format!("{error:?}"));
    assert_eq!(fixture.tip("child"), tip);
    expect![[r#"{Identity("alice@example.com")}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").owners));
}

#[test]
fn creating_over_a_plain_branch_is_refused() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("unlogged", "main");
    let error =
        fixture.cabaret.create(&id("unlogged"), "unlogged", &nebts![id("main")], &alice(), &short_id()).unwrap_err();
    expect!["unlogged already exists"].assert_eq(&format!("{error:?}"));
}

#[test]
fn creating_an_archived_change_is_refused() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.archive("child");
    fixture.delete_branch("child");
    let error = fixture.cabaret.create(&id("child"), "child", &nebts![id("main")], &alice(), &short_id()).unwrap_err();
    expect!["child already exists, archived"].assert_eq(&format!("{error:?}"));
}

#[test]
fn creating_child_of_archived_change_refuses_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("done", "main", &alice());
    fixture.archive("done");
    let error = fixture.cabaret.create(&id("child"), "child", &nebts![id("done")], &alice(), &short_id()).unwrap_err();
    expect!["refused: its parents need fixing, to main"].assert_eq(&format!("{error:?}"));
    expect![[r#"{"done", "main"}"#]].assert_eq(&format!("{:?}", fixture.cabaret.changes().unwrap()));
    let allow = BTreeSet::from([SafeguardKind::ShortId, SafeguardKind::UnfixedParents]);
    fixture.cabaret.create(&id("child"), "child", &nebts![id("done")], &alice(), &allow).unwrap();
    expect![[r#"{"done"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

#[test]
fn creating_a_parent_with_an_existing_id_is_refused() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.create("sibling", "main", &alice());
    let error =
        fixture.cabaret.create_parent(&id("sibling"), "sibling", &id("child"), &alice(), &short_id()).unwrap_err();
    expect!["sibling already exists"].assert_eq(&format!("{error:?}"));
    expect![[r#"{"main"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

#[test]
fn creating_without_a_title_is_refused() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let error = fixture.cabaret.create(&id("child"), " ", &nebts![id("main")], &alice(), &short_id()).unwrap_err();
    expect!["a title cannot be blank"].assert_eq(&format!("{error:?}"));
}

#[test]
fn long_title_is_refused_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let parents = nebts![id("main")];
    let create = |change: &str, title: &str, allow: &[SafeguardKind]| {
        let allow = allow.iter().copied().collect();
        fixture.cabaret.create(&id(change), title, &parents, &alice(), &allow)
    };
    // Counted in characters, not bytes.
    create("longest-title", &"é".repeat(60), &[]).unwrap();
    let long = "a".repeat(61);
    let refused = expect!["refused: its title is 61 characters, over 60; detail belongs in the description"];
    refused.assert_eq(&format!("{:?}", create("long-title", &long, &[]).unwrap_err()));
    let retitled = fixture.cabaret.set_title(&id("longest-title"), Some(long.clone()), &BTreeSet::new());
    refused.assert_eq(&format!("{:?}", retitled.unwrap_err()));
    create("long-title", &long, &[SafeguardKind::LongTitle]).unwrap();
}

#[test]
fn short_id_is_refused_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let parents = nebts![id("main")];
    let create = |change: &str, allow: &BTreeSet<SafeguardKind>| {
        fixture.cabaret.create(&id(change), "Fix a typo", &parents, &alice(), allow)
    };
    expect!["refused: fix-typos is under 10 characters, so may be chosen twice; leave it to be generated"]
        .assert_eq(&format!("{:?}", create("fix-typos", &BTreeSet::new()).unwrap_err()));
    create("fix-typos", &short_id()).unwrap();
    create("fix-a-typo", &BTreeSet::new()).unwrap();
}

#[test]
fn title_of_two_lines_is_refused() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let error = fixture.cabaret.set_title(&id("main"), Some("One\ntwo".into()), &BTreeSet::new()).unwrap_err();
    expect!["a title is one line"].assert_eq(&format!("{error:?}"));
}

#[test]
fn title_may_be_any_text() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.cabaret.create(&id("child"), "Fix: a typo?", &nebts![id("main")], &alice(), &short_id()).unwrap();
    expect!["Fix: a typo?"].assert_eq(&fixture.snapshot("child").title.unwrap());
}

#[test]
fn titles_cover_changes_with_one() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.branch("unlogged", "main");
    expect![[r#"
        {
            "child": "child",
        }
    "#]]
    .assert_debug_eq(&fixture.cabaret.titles().unwrap());
}

#[test]
fn goes_between_the_parents_and_children_given() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("other", "main", &alice());
    fixture.create("child", "main", &alice());
    fixture.create("grandchild", "child", &alice());
    fixture.create("sibling", "other", &alice());
    let between = |change: &str, parents: NEBTreeSet<ChangeId>, children: &[&str]| {
        let children = children.iter().map(|child| id(child)).collect();
        let place = Place::Between { parents: &parents, children: &children };
        match fixture.cabaret.create_placed(&id(change), change, place, &alice(), &short_id()) {
            Ok(()) => {
                let open = fixture.cabaret.open_changes().unwrap();
                let lines: Vec<_> =
                    open.iter().map(|open| format!("{} on {:?}\n", open.change, open.parents)).collect();
                lines.concat()
            }
            Err(error) => format!("{error:?}"),
        }
    };
    // What a child was on besides, it stays on.
    expect![[r#"
        between on {"main"}
        child on {"between"}
        grandchild on {"child"}
        main on {}
        other on {"main"}
        sibling on {"between", "other"}
    "#]]
    .assert_eq(&between("between", nebts![id("main")], &["child", "sibling"]));
    // What it is on by way of another parent, it is not left on besides.
    expect![[r#"
        between on {"further"}
        child on {"between"}
        further on {"other"}
        grandchild on {"child"}
        main on {}
        other on {"main"}
        sibling on {"between", "other"}
    "#]]
    .assert_eq(&between("further", nebts![id("other")], &["between"]));
    expect!["cycle cannot be both on and under child"].assert_eq(&between(
        "cycle",
        nebts![id("grandchild")],
        &["child"],
    ));
    expect!["itself cannot be both on and under child"].assert_eq(&between("itself", nebts![id("child")], &["child"]));
}
