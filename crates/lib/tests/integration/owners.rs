//! Owners: who shepherds a change, and the safeguards on removing them.

use std::collections::BTreeSet;

use cabaret_lib::{Identity, safeguard::SafeguardKind};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, id, shown};

/// `change`, owned by alice, the fixture's identity, and bob.
fn co_owned() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("change", "main", &alice());
    fixture.cabaret.add_owner(&id("change"), &bob()).unwrap();
    fixture
}

fn owners(fixture: &Fixture) -> String {
    let owners: Vec<String> = fixture.snapshot("change").owners.iter().map(Identity::to_string).collect();
    owners.join(" ")
}

#[test]
fn removing_yourself_needs_no_allowing() {
    let fixture = co_owned();
    expect!["done"].assert_eq(&shown(fixture.cabaret.remove_owner(&id("change"), &alice(), &BTreeSet::new())));
    expect!["bob@example.com"].assert_eq(&owners(&fixture));
}

#[test]
fn removing_others_refuses_unless_allowed() {
    let fixture = co_owned();
    expect!["refused: bob@example.com would no longer own it"].assert_eq(&shown(fixture.cabaret.remove_owner(
        &id("change"),
        &bob(),
        &BTreeSet::new(),
    )));
    expect!["alice@example.com bob@example.com"].assert_eq(&owners(&fixture));
    let allow = BTreeSet::from([SafeguardKind::RemovesOthers]);
    expect!["done"].assert_eq(&shown(fixture.cabaret.remove_owner(&id("change"), &bob(), &allow)));
    expect!["alice@example.com"].assert_eq(&owners(&fixture));
}

#[test]
fn leaving_no_owners_refuses_unless_allowed() {
    let fixture = co_owned();
    let everyone = BTreeSet::from([SafeguardKind::RemovesOthers]);
    expect!["refused: it would have no owners"].assert_eq(&shown(fixture.cabaret.set_owners(
        &id("change"),
        &[].into(),
        &everyone,
    )));
    let allow = BTreeSet::from([SafeguardKind::RemovesOthers, SafeguardKind::Ownerless]);
    expect!["done"].assert_eq(&shown(fixture.cabaret.set_owners(&id("change"), &[].into(), &allow)));
    expect![""].assert_eq(&owners(&fixture));
}

#[test]
fn people_include_reviewers_who_no_longer_own_anything() {
    let fixture = co_owned();
    fixture.commit("change", &[("change.txt", "change\n")]);
    fixture.mark_all("change");
    fixture.cabaret.remove_owner(&id("change"), &alice(), &BTreeSet::new()).unwrap();
    expect!["bob@example.com"].assert_eq(&owners(&fixture));
    let people: Vec<String> = fixture.cabaret.people().unwrap().iter().map(Identity::to_string).collect();
    expect!["alice@example.com bob@example.com"].assert_eq(&people.join(" "));
}
