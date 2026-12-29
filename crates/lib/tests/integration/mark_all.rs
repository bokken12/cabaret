//! A review of a whole change at once, as a forge's approval is: every file is reviewed as the
//! tip then had it, whatever was marked before.

use cabaret_lib::{
    DiffView, Identity, RevisionId, Scope,
    log::{ForgeEvent, LogAction},
};
use expect_test::expect;

use super::fixture::{Fixture, PLACE, alice, bob, id};

/// `child` on `main`, owned by alice and bob, adds two files; the fixture acts as bob.
fn child() -> Fixture {
    let mut fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.cabaret.add_owner(&id("child"), &bob()).unwrap();
    fixture.commit("child", &[("one.txt", "one\n"), ("two.txt", "two\n")]);
    fixture.cabaret.set_config(Scope::Local, &bob()).unwrap();
    fixture
}

/// Bob reviewing the whole of `child` at `revision`, as the forge event at `time` says.
fn mark_all(fixture: &Fixture, time: i64, revision: RevisionId) {
    let event = ForgeEvent {
        id: format!("review-{time}").parse().unwrap(),
        place: PLACE,
        author: Identity("github:bob".into()),
        by_app: false,
        time,
        actions: vec![LogAction::MarkAll { reviewer: bob(), revision }],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[event]).unwrap();
}

/// The files of `child` bob has left to review.
fn left(fixture: &Fixture) -> String {
    let files = fixture.cabaret.view_files(&id("child"), DiffView::Review, &[]).unwrap();
    format!("{:?}", files.iter().map(|file| file.path().to_string()).collect::<Vec<_>>())
}

#[test]
fn leaves_only_what_changes_after_it() {
    let fixture = child();
    expect![[r#"["one.txt", "two.txt"]"#]].assert_eq(&left(&fixture));
    mark_all(&fixture, 10, fixture.tip("child"));
    expect!["[]"].assert_eq(&left(&fixture));
    fixture.commit("child", &[("one.txt", "one more\n"), ("three.txt", "three\n")]);
    expect![[r#"["one.txt", "three.txt"]"#]].assert_eq(&left(&fixture));
}

#[test]
fn files_marked_since_stay_marked_until_the_next() {
    let fixture = child();
    let reviewed = fixture.tip("child");
    mark_all(&fixture, 10, reviewed);
    fixture.commit("child", &[("one.txt", "one more\n")]);
    fixture.mark_all("child");
    expect!["[]"].assert_eq(&left(&fixture));
    mark_all(&fixture, 20, reviewed);
    expect![[r#"["one.txt"]"#]].assert_eq(&left(&fixture));
}
