//! What a change says that its forge change does not yet.

use std::collections::BTreeSet;

use cabaret_lib::{
    ForgeChangeId, ForgeSyncing, Identity, Scope,
    log::{self, EventPlace, ForgeEvent, Format, LogAction},
};
use expect_test::{Expect, expect};

use super::fixture::{Fixture, PLACE, alice, bob, id};

/// `child` and `other` on `main`, owned by alice, who the fixture acts as.
fn child() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("other", "main", &alice());
    fixture.create("child", "main", &alice());
    fixture
}

/// `child`'s forge change being opened as `title` into `main`.
fn opened(title: &str) -> ForgeEvent {
    ForgeEvent {
        id: "opened".parse().unwrap(),
        place: PLACE,
        author: Identity("github:alice".into()),
        time: 20,
        actions: vec![
            LogAction::AddOwner { owner: Identity("github:alice".into()) },
            LogAction::SetTitle { title: Some(title.into()) },
            LogAction::AddParent { parent: id("main") },
        ],
    }
}

fn check(fixture: &Fixture, expected: &Expect) {
    expected.assert_eq(&format!("{:?}", fixture.cabaret.forge_exports().unwrap()));
}

#[test]
fn opens_forge_change_once_up_for_review_with_something_to_review() {
    let fixture = child();
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    check(&fixture, &expect!["[]"]);
    fixture.request_review("child");
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: None, title: "child", parent: "main", description: None }]"#
        ]],
    );
    fixture.request_review("other");
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: None, title: "child", parent: "main", description: None }]"#
        ]],
    );
}

#[test]
fn imported_forge_change_has_nothing_to_export() {
    let fixture = child();
    fixture.request_review("child");
    fixture.cabaret.import_forge_events(&id("child"), &[opened("child")]).unwrap();
    check(&fixture, &expect!["[]"]);
}

#[test]
fn edits_made_knowing_forge_change_are_exported() {
    let fixture = child();
    fixture.cabaret.import_forge_events(&id("child"), &[opened("Opened on forge")]).unwrap();
    fixture.cabaret.set_title(&id("child"), Some("Retitled here".into()), &BTreeSet::new()).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: Some(ForgeChangeId(1)), title: Some("Opened on forge"), description: None, parents: {"main"} }), title: "Retitled here", parent: "main", description: None }]"#
        ]],
    );
    let allow = BTreeSet::from(["unfixed-parents".parse().unwrap(), "base-moves".parse().unwrap()]);
    fixture.cabaret.add_parent(&id("child"), &id("other"), &allow).unwrap();
    check(&fixture, &expect!["[]"]);
    fixture.cabaret.remove_parent(&id("child"), &id("main"), &allow).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: Some(ForgeChangeId(1)), title: Some("Opened on forge"), description: None, parents: {"main"} }), title: "Retitled here", parent: "other", description: None }]"#
        ]],
    );
}

/// As when one is closed and another opened from the same branch, into another parent.
#[test]
fn latest_forge_change_of_a_branch_is_the_one_exported_to() {
    let fixture = child();
    let again = ForgeEvent {
        id: "opened-again".parse().unwrap(),
        place: EventPlace { forge_change: ForgeChangeId(2), nth: 0 },
        time: 30,
        actions: vec![
            LogAction::SetTitle { title: Some("Opened again".into()) },
            LogAction::AddParent { parent: id("other") },
        ],
        ..opened("Opened first")
    };
    fixture.cabaret.import_forge_events(&id("child"), &[opened("Opened first"), again]).unwrap();
    fixture.cabaret.fix_parents(&id("child"), &BTreeSet::new()).unwrap();
    check(&fixture, &expect!["[]"]);
    fixture.cabaret.set_title(&id("child"), Some("Retitled here".into()), &BTreeSet::new()).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: Some(ForgeChangeId(2)), title: Some("Opened again"), description: None, parents: {"other"} }), title: "Retitled here", parent: "other", description: None }]"#
        ]],
    );
}

#[test]
fn events_not_saying_their_forge_change_are_taken_for_the_latest() {
    let fixture = child();
    let stored = log::render(&opened("Opened on forge").actions).unwrap();
    let event = fixture.stored_commit(Format::V2, &[], 20, &stored, Some("opened"));
    fixture.move_log("child", fixture.log_commit(&[fixture.log_head("child"), event], 25, &[]));
    check(&fixture, &expect!["[]"]);
    fixture.cabaret.set_title(&id("child"), Some("Retitled here".into()), &BTreeSet::new()).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: None, title: Some("Opened on forge"), description: None, parents: {"main"} }), title: "Retitled here", parent: "main", description: None }]"#
        ]],
    );

    let retitled = ForgeEvent {
        id: "retitled".parse().unwrap(),
        time: i64::MAX / 2,
        actions: vec![LogAction::SetTitle { title: Some("Retitled on forge".into()) }],
        ..opened("")
    };
    fixture.cabaret.import_forge_events(&id("child"), &[retitled]).unwrap();
    check(&fixture, &expect!["[]"]);
    fixture.cabaret.set_title(&id("child"), Some("Retitled here".into()), &BTreeSet::new()).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: Some(ForgeChangeId(1)), title: Some("Retitled on forge"), description: None, parents: {"main"} }), title: "Retitled here", parent: "main", description: None }]"#
        ]],
    );
}

#[test]
fn title_cleared_here_is_exported_as_change_id() {
    let fixture = child();
    fixture.cabaret.import_forge_events(&id("child"), &[opened("Opened on forge")]).unwrap();
    fixture.cabaret.set_title(&id("child"), None, &BTreeSet::new()).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: Some(ForgeChangeId(1)), title: Some("Opened on forge"), description: None, parents: {"main"} }), title: "child", parent: "main", description: None }]"#
        ]],
    );
}

#[test]
fn cleared_title_forge_change_already_has_is_not_exported() {
    let fixture = child();
    fixture.cabaret.import_forge_events(&id("child"), &[opened("child")]).unwrap();
    fixture.cabaret.set_title(&id("child"), None, &BTreeSet::new()).unwrap();
    check(&fixture, &expect!["[]"]);
}

#[test]
fn edit_made_before_seeing_forge_change_loses_to_it() {
    let fixture = child();
    fixture.cabaret.set_title(&id("child"), Some("Titled before importing".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.import_forge_events(&id("child"), &[opened("Opened on forge")]).unwrap();
    check(&fixture, &expect!["[]"]);
}

#[test]
fn changes_of_others_are_left_alone_unless_told_and_archived_ones_always() {
    let mut fixture = child();
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.request_review("child");
    fixture.create("theirs", "main", &bob());
    fixture.commit("theirs", &[("greeting.txt", "hey\n")]);
    fixture
        .cabaret
        .set_reviewing(&id("theirs"), cabaret_lib::Reviewing::Owners, &BTreeSet::from(["non-owner".parse().unwrap()]))
        .unwrap();
    fixture.cabaret.set_config(Scope::Local, &ForgeSyncing::ImportExport).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: None, title: "child", parent: "main", description: None }]"#
        ]],
    );
    fixture.archive("child");
    check(&fixture, &expect!["[]"]);
    fixture.cabaret.set_config(Scope::Local, &ForgeSyncing::ImportExportAll).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "theirs", forge: None, title: "theirs", parent: "main", description: None }]"#
        ]],
    );
}

/// `child`'s forge change having its description set to `description`.
fn described(description: Option<&str>) -> ForgeEvent {
    ForgeEvent {
        id: "described".parse().unwrap(),
        place: PLACE,
        author: Identity("github:alice".into()),
        time: 30,
        actions: vec![LogAction::SetDescription { description: description.map(str::to_owned) }],
    }
}

#[test]
fn forge_change_opens_with_description() {
    let fixture = child();
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.cabaret.set_description(&id("child"), Some("Greets less formally.".into())).unwrap();
    fixture.request_review("child");
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: None, title: "child", parent: "main", description: Some("Greets less formally.") }]"#
        ]],
    );
}

#[test]
fn description_forge_change_holds_is_not_exported() {
    let fixture = child();
    fixture
        .cabaret
        .import_forge_events(&id("child"), &[opened("child"), described(Some("Described on forge."))])
        .unwrap();
    check(&fixture, &expect!["[]"]);
}

#[test]
fn description_edited_or_cleared_here_is_exported() {
    let fixture = child();
    fixture
        .cabaret
        .import_forge_events(&id("child"), &[opened("child"), described(Some("Described on forge."))])
        .unwrap();
    fixture.cabaret.set_description(&id("child"), Some("Described here.".into())).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: Some(ForgeChangeId(1)), title: Some("child"), description: Some("Described on forge."), parents: {"main"} }), title: "child", parent: "main", description: Some("Described here.") }]"#
        ]],
    );
    fixture.cabaret.set_description(&id("child"), None).unwrap();
    check(
        &fixture,
        &expect![[
            r#"[ForgeExport { change: "child", forge: Some(ForgeChange { number: Some(ForgeChangeId(1)), title: Some("child"), description: Some("Described on forge."), parents: {"main"} }), title: "child", parent: "main", description: None }]"#
        ]],
    );
}

#[test]
fn description_forge_says_back_is_not_exported_again() {
    let fixture = child();
    fixture.cabaret.import_forge_events(&id("child"), &[opened("child")]).unwrap();
    fixture.cabaret.set_description(&id("child"), Some("Described here.".into())).unwrap();
    fixture.cabaret.import_forge_events(&id("child"), &[described(Some("Described here."))]).unwrap();
    check(&fixture, &expect!["[]"]);
}

/// `child` with a forge change, titled, described, and reviewed and endorsed by alice, its one
/// owner.
fn forge_change() -> Fixture {
    let fixture = child();
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.cabaret.set_title(&id("child"), Some("Greet briefly".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_description(&id("child"), Some("Shorter is friendlier.\n".into())).unwrap();
    fixture.mark_all("child");
    fixture.endorse("child");
    let opened = ForgeEvent {
        id: "opened".parse().unwrap(),
        place: PLACE,
        author: Identity("github:alice".into()),
        time: 20,
        actions: vec![LogAction::SetTitle { title: Some("Greet briefly".into()) }],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[opened]).unwrap();
    fixture
}

fn forge_merge(fixture: &Fixture, change: &str) -> String {
    match fixture.cabaret.forge_merge(&id(change), &BTreeSet::new()) {
        Ok(merge) => format!("{merge:#?}"),
        Err(error) => format!("{error:?}"),
    }
}

#[test]
fn change_without_forge_change_lands_here() {
    let fixture = child();
    expect!["None"].assert_eq(&forge_merge(&fixture, "child"));
}

#[test]
fn landing_asks_forge_for_merge_commit_worded_as_one_made_here() {
    let fixture = forge_change();
    expect![[r#"
        Some(
            ForgeMerge {
                change: "child",
                parent: "main",
                revision: RevisionId(
                    Sha1(<tip>),
                ),
                title: "Greet briefly",
                message: "Shorter is friendlier.\n\nChange: child\n",
            },
        )"#]]
    .assert_eq(&forge_merge(&fixture, "child").replace(&fixture.tip("child").to_string(), "<tip>"));
}

#[test]
fn landing_through_forge_weighs_safeguards() {
    let fixture = forge_change();
    fixture.cabaret.add_owner(&id("child"), &bob()).unwrap();
    expect!["refused: files left to review by: bob@example.com; owners not yet endorsed: bob@example.com"]
        .assert_eq(&forge_merge(&fixture, "child"));
}
