//! An open change exists by its branch, so one without is not to be written; but its log can
//! outlive or precede the branch, and what other changes need of it there is still read. An
//! archived one is where its log says archiving left it, and needs no branch.

use std::collections::BTreeSet;

use cabaret_forge::github::Response;
use cabaret_lib::log::{ForgeEvent, LogAction};
use expect_test::expect;

use super::fixture::{Fixture, PLACE, alice, id};

/// `child` on `parent` on `main`, `parent` landed.
fn landed_parent() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("main.txt", "main\n")]);
    fixture.create("parent", "main", &alice());
    fixture.commit("parent", &[("parent.txt", "parent\n")]);
    fixture.create("child", "parent", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.mark_all("parent");
    fixture.endorse("parent");
    fixture.cabaret.land(&id("parent"), &BTreeSet::new()).unwrap();
    fixture
}

#[test]
fn lands_are_listed_after_their_branches_go() {
    let fixture = landed_parent();
    let before = format!("{:?}", fixture.cabaret.show_text(&id("main")).unwrap());
    assert!(before.contains("parent"));
    fixture.delete_branch("parent");
    assert_eq!(format!("{:?}", fixture.cabaret.show_text(&id("main")).unwrap()), before);
}

#[test]
fn archived_parent_without_branch_can_be_fixed_past() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.archive("child");
    fixture.archive("parent");
    fixture.delete_branch("parent");
    // Refused for its unfixed parents rather than failing to read them.
    let error = fixture.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap_err();
    assert!(format!("{error:?}").contains("main"), "{error:?}");
}

#[test]
fn open_change_without_branch_is_not_written() {
    let fixture = landed_parent();
    fixture.delete_branch("child");
    assert!(!fixture.cabaret.changes().unwrap().contains(&id("child")));
    assert!(fixture.cabaret.set_title(&id("child"), Some("Titled".into()), &BTreeSet::new()).is_err());
}

#[test]
fn archived_change_is_the_same_without_its_branch() {
    let fixture = landed_parent();
    let before = fixture.state();
    fixture.delete_branch("parent");
    assert_eq!(fixture.state(), before);
}

#[test]
fn archived_change_without_branch_is_not_checked_out() {
    let fixture = landed_parent();
    fixture.delete_branch("parent");
    let error = fixture.cabaret.workspace_add(&id("parent"), None).unwrap_err();
    expect!["parent has no branch to check out"].assert_eq(&format!("{error:?}"));
}

#[test]
fn unarchiving_gives_back_a_branch_where_the_change_was_left() {
    let fixture = landed_parent();
    let tip = fixture.tip("parent");
    fixture.delete_branch("parent");
    fixture.cabaret.unarchive(&id("parent"), &BTreeSet::new()).unwrap();
    fixture.commit("parent", &[("more.txt", "more\n")]);
    assert_eq!(fixture.parents(fixture.tip("parent")), [tip]);
    assert!(!fixture.snapshot("parent").archived);
}

/// A forge says of what it merges that it closed it too, naming no revision.
#[test]
fn closing_what_was_merged_leaves_it_where_it_merged() {
    let fixture = landed_parent();
    let tip = fixture.tip("parent");
    let closed = ForgeEvent {
        id: "closed-1".parse().unwrap(),
        place: PLACE,
        author: alice(),
        by_app: false,
        time: i64::MAX / 2,
        actions: vec![LogAction::Archive { tip: None }],
    };
    fixture.cabaret.import_forge_events(&id("parent"), &[closed]).unwrap();
    fixture.delete_branch("parent");
    assert_eq!(fixture.tip("parent"), tip);
}

#[test]
fn change_whose_parent_has_no_branch_is_written() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.delete_branch("parent");
    fixture.cabaret.set_title(&id("child"), Some("Titled".into()), &BTreeSet::new()).unwrap();
    // Refused for what the parent is rather than failing to read it.
    let error = fixture.cabaret.set_permanent(&id("child"), true, &BTreeSet::new()).unwrap_err();
    assert!(format!("{error:?}").contains("parents not permanent: “parent”"), "{error:?}");
}

#[test]
fn forge_merge_is_recorded_whether_or_not_the_change_has_a_branch() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let response = include_str!("../../../forge/tests/unit/github_responses/merged.json");
    let pull_request = serde_json::from_str::<Response>(response).unwrap().pull_request().unwrap();
    let merge = pull_request.merge().unwrap().unwrap();
    fixture.cabaret.import_pull_request(&pull_request, Some(merge.onto)).unwrap();
    assert!(fixture.metadata("main").contains("receive"));
}

#[test]
fn prune_passes_over_workspace_on_branch_yet_to_exist() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.checkout("child");
    fixture.delete_branch("child");
    fixture.cabaret.workspace_prune().unwrap();
}

#[test]
fn change_without_branch_is_still_named() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.cabaret.set_title(&id("child"), Some("Titled".into()), &BTreeSet::new()).unwrap();
    fixture.delete_branch("child");
    expect!["Titled"].assert_eq(&fixture.cabaret.name(&id("child")).unwrap());
    expect!["“Titled”"].assert_eq(&fixture.cabaret.called(&id("child")).unwrap());
}
