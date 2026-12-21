//! A change exists by its branch, so one without is not to be written; but its log can outlive or
//! precede the branch, and what other changes need of it there is still read.

use std::collections::BTreeSet;

use cabaret_forge::github::Response;
use cabaret_transaction::Store;
use cabaret_types::safeguard::SafeguardKind;

use super::fixture::{Fixture, alice, id};

/// `child` on `parent` on `main`, `parent` landed.
fn landed_parent() -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("main.txt", "main\n")]);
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
    let before = format!("{:?}", fixture.cabaret.show_page(&id("main")).unwrap());
    assert!(before.contains("parent"));
    fixture.delete_branch("parent");
    assert_eq!(format!("{:?}", fixture.cabaret.show_page(&id("main")).unwrap()), before);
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
fn change_without_branch_is_not_written() {
    let fixture = landed_parent();
    fixture.delete_branch("parent");
    assert!(fixture.cabaret.set_title(&id("parent"), Some("Titled".into())).is_err());
}

#[test]
fn change_whose_parent_has_no_branch_is_written() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.delete_branch("parent");
    fixture.cabaret.set_title(&id("child"), Some("Titled".into())).unwrap();
    // Refused for what the parent is rather than failing to read it.
    let error = fixture.cabaret.set_permanent(&id("child"), true, &BTreeSet::new()).unwrap_err();
    assert!(format!("{error:?}").contains("parents not permanent: parent"), "{error:?}");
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

/// A change's standing is folded apart from the change once its branch is gone.
#[test]
fn standing_is_the_same_without_the_branch() {
    let fixture = landed_parent();
    fixture.cabaret.set_permanent(&id("main"), true, &BTreeSet::from([SafeguardKind::NonOwner])).unwrap();
    let store = Store::open(fixture.path("main")).unwrap();
    let standing = |change: &str| store.query(|txn| txn.standing(&id(change))).unwrap();
    for change in ["main", "parent", "child"] {
        let before = standing(change);
        fixture.delete_branch(change);
        assert_eq!(standing(change), before, "{change}");
    }
}
