//! Archiving: setting a change aside, and the safeguards on doing so or undoing it.

use std::collections::BTreeSet;

use cabaret_lib::{Error, safeguard::SafeguardKind};
use expect_test::expect;

use super::fixture::{Fixture, alice, id};

/// `parent` on `main`, and `child` on `parent`.
fn stacked() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture
}

fn shown(attempt: cabaret_lib::Result<()>) -> String {
    match attempt {
        Ok(()) => "done".to_owned(),
        Err(Error::Refused(refused)) => {
            let shown: Vec<String> = refused.iter().map(ToString::to_string).collect();
            format!("refused: {}", shown.join("; "))
        }
        Err(error) => format!("error: {error:?}"),
    }
}

fn archive(fixture: &Fixture, change: &str, allow: &BTreeSet<SafeguardKind>) -> String {
    shown(fixture.cabaret.archive(&id(change), allow))
}

fn unarchive(fixture: &Fixture, change: &str, allow: &BTreeSet<SafeguardKind>) -> String {
    shown(fixture.cabaret.unarchive(&id(change), allow))
}

#[test]
fn open_children_refuse_unless_allowed() {
    let fixture = stacked();
    expect!["refused: children still landing into it: child"].assert_eq(&archive(&fixture, "parent", &BTreeSet::new()));
    let allow = BTreeSet::from([SafeguardKind::OpenChildren]);
    expect!["done"].assert_eq(&archive(&fixture, "parent", &allow));
    expect![[r#"{"parent"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").parents));
}

#[test]
fn permanent_refuses_unless_allowed() {
    let fixture = stacked();
    fixture.cabaret.set_permanent(&id("child"), true, &BTreeSet::from([SafeguardKind::ImpermanentParents])).unwrap();
    expect!["refused: it is permanent"].assert_eq(&archive(&fixture, "child", &BTreeSet::new()));
    let allow = BTreeSet::from([SafeguardKind::Permanent]);
    expect!["done"].assert_eq(&archive(&fixture, "child", &allow));
}

#[test]
fn archived_parents_refuse_unarchiving_unless_allowed() {
    let fixture = stacked();
    fixture.archive("child");
    fixture.archive("parent");
    expect!["refused: its parents need fixing, to main"].assert_eq(&unarchive(&fixture, "child", &BTreeSet::new()));
    expect!["done"].assert_eq(&unarchive(&fixture, "child", &BTreeSet::from([SafeguardKind::UnfixedParents])));
}

#[test]
fn redundant_parent_refuses_unarchiving_unless_allowed() {
    let fixture = stacked();
    let allow = BTreeSet::from([SafeguardKind::UnfixedParents]);
    fixture.cabaret.add_parent(&id("child"), &id("main"), &allow).unwrap();
    fixture.archive("child");
    expect!["refused: its parents need fixing, to parent"].assert_eq(&unarchive(&fixture, "child", &BTreeSet::new()));
    expect!["done"].assert_eq(&unarchive(&fixture, "child", &allow));
}

#[test]
fn archiving_records_the_tip_and_keeps_it_with_the_log() {
    let fixture = stacked();
    let tip = fixture.commit("child", &[("child.txt", "child\n")]);
    let before = fixture.log_head("child");
    fixture.archive("child");
    expect![[r#"
        message "{\"action\":\"archive\",\"tip\":\"<tip>\"}\n"
        actions.jsonl "{\"action\":\"archive\",\"tip\":\"<tip>\"}\n"
        description.md ""
        format "v2"
    "#]]
    .assert_eq(&fixture.metadata("child").replace(&tip.to_string(), "<tip>"));
    assert_eq!(fixture.parents(fixture.log_head("child")), [before, tip]);
}

#[test]
fn archived_change_stays_at_its_tip_whatever_its_branch() {
    let fixture = stacked();
    let tip = fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.archive("child");
    fixture.move_branch("child", fixture.tip("main"));
    assert_eq!(fixture.tip("child"), tip);
    fixture.delete_branch("child");
    assert_eq!(fixture.tip("child"), tip);
    let files = fixture.cabaret.changed_files(&id("child"), &[]).unwrap();
    expect![[r#"["child.txt"]"#]]
        .assert_eq(&format!("{:?}", files.iter().map(|file| file.path().to_string()).collect::<Vec<_>>()));
}

#[test]
fn change_without_a_branch_is_not_archived() {
    let fixture = stacked();
    fixture.delete_branch("child");
    expect![[r#"error: The ref partially named "refs/heads/child" could not be found"#]].assert_eq(&archive(
        &fixture,
        "child",
        &BTreeSet::new(),
    ));
}

#[test]
fn unarchiving_brings_back_a_branch_that_is_gone() {
    let fixture = stacked();
    let tip = fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.archive("child");
    fixture.delete_branch("child");
    expect!["done"].assert_eq(&unarchive(&fixture, "child", &BTreeSet::new()));
    assert_eq!(fixture.branch_tip("child"), Some(tip));
    assert_eq!(fixture.tip("child"), tip);
}

#[test]
fn unarchiving_reads_the_change_at_its_branch_again() {
    let fixture = stacked();
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.archive("child");
    let moved = fixture.tip("main");
    fixture.move_branch("child", moved);
    expect!["done"].assert_eq(&unarchive(&fixture, "child", &BTreeSet::new()));
    assert_eq!(fixture.branch_tip("child"), Some(moved));
    assert_eq!(fixture.tip("child"), moved);
}

#[test]
fn archived_change_is_not_rebased() {
    let fixture = stacked();
    fixture.commit("parent", &[("parent.txt", "parent\n")]);
    fixture.archive("child");
    let tip = fixture.tip("child");
    let rebased = fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).map(|_| ());
    expect!["error: child is archived, so stays where its archive left it"].assert_eq(&shown(rebased));
    assert_eq!(fixture.branch_tip("child"), Some(tip));
}

/// The first format's archive recorded no tip, so the change is read at its branch as an open one is.
#[test]
fn archive_of_first_format_reads_at_the_branch() {
    let fixture = stacked();
    let tip = fixture.commit("child", &[("child.txt", "child\n")]);
    let archived = fixture.first_format_commit(
        &[fixture.log_head("child")],
        10,
        "{\"action\":\"set-archived\",\"archived\":true}\n",
    );
    fixture.move_log("child", archived);
    assert!(fixture.snapshot("child").archived);
    assert_eq!(fixture.tip("child"), tip);
    let moved = fixture.tip("main");
    fixture.move_branch("child", moved);
    assert_eq!(fixture.tip("child"), moved);
    let unarchived = fixture.first_format_commit(&[archived], 20, "{\"action\":\"set-archived\",\"archived\":false}\n");
    fixture.move_log("child", unarchived);
    assert!(!fixture.snapshot("child").archived);
}

/// As when one device imports a forge event in the first format and another in the second.
#[test]
fn archive_of_first_format_forgets_no_recorded_tip() {
    let fixture = stacked();
    let tip = fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.archive("child");
    let again = fixture.first_format_commit(
        &[fixture.log_head("child")],
        10,
        "{\"action\":\"set-archived\",\"archived\":true}\n",
    );
    fixture.move_log("child", again);
    fixture.delete_branch("child");
    assert_eq!(fixture.tip("child"), tip);
}
