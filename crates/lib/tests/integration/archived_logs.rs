//! Logs that origin keeps only in its archive, which are read and written like any other but by
//! asking for their change.

use std::collections::BTreeSet;

use cabaret_lib::{Actor, DiffView, safeguard::SafeguardKind};
use expect_test::expect;
use nonempty_collections::nebts;

use super::fixture::{Fixture, alice, id, short_id};

/// Origin with `team/child` landed on `main`, titled and unreviewed, its log archived, and a
/// repository of hers that first synced after.
fn archived() -> (Fixture, Fixture) {
    let origin = Fixture::bare();
    origin.solo_root("main", &[]);
    origin.create("team/child", "main", &alice());
    origin.cabaret.set_title(&id("team/child"), Some("Add child".into()), &BTreeSet::new()).unwrap();
    origin.commit("team/child", &[("child.txt", "child\n")]);
    let allow = BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::Unendorsed]);
    origin.cabaret.land(&id("team/child"), &allow).unwrap();
    origin.move_to_archive("team/child");
    let mut clone = Fixture::with_origin(&origin);
    clone.cabaret = clone.cabaret.acting_as(Actor::Authenticated(alice()));
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    (origin, clone)
}

#[test]
fn change_with_its_log_archived_is_read_by_its_id_alone() {
    let (_origin, clone) = archived();
    expect![[r#"{"main"}"#]].assert_eq(&format!("{:?}", clone.cabaret.changes().unwrap()));
    expect![[r#"
        team/child b71bfe78
          parents main
          owners alice@example.com
          archived
          title Add child
          base d153c996
          diff +child.txt
    "#]]
    .assert_eq(&clone.show("team/child"));
    let main = clone.cabaret.show_text(&id("main")).unwrap().to_string();
    expect![[r#"
        Landed:
        team/child Add child
    "#]]
    .assert_eq(&main[main.find("Landed:").unwrap()..]);
}

#[test]
fn name_of_change_with_its_log_archived_is_refused() {
    let (_origin, clone) = archived();
    let created = clone.cabaret.create(&id("team/child"), "team/child", &nebts![id("main")], &alice(), &short_id());
    let error = created.unwrap_err();
    expect!["team/child already exists, archived"].assert_eq(&format!("{error:?}"));
}

#[test]
fn writing_to_archived_log_gives_it_a_ref_again() {
    let (origin, clone) = archived();
    assert!(!clone.has_log("team/child"));
    assert_eq!(clone.cabaret.view_files(&id("team/child"), DiffView::Review, &[]).unwrap().len(), 1);
    clone.mark_all("team/child");
    clone.cabaret.sync().unwrap();
    for fixture in [&origin, &clone] {
        assert!(fixture.has_log("team/child"));
        assert!(fixture.snapshot("team/child").archived);
    }
    assert_eq!(origin.log_head("team/child"), clone.log_head("team/child"));
    assert_eq!(clone.cabaret.view_files(&id("team/child"), DiffView::Review, &[]).unwrap().len(), 0);
}
