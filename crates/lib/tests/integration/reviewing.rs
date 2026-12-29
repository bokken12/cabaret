//! Who a change is up for review by, and the safeguards on setting it.

use std::{collections::BTreeSet, fmt::Write};

use cabaret_lib::{
    Identity, Reviewing, Scope,
    log::{ForgeEvent, LogAction},
    safeguard::SafeguardKind,
};
use expect_test::expect;

use super::fixture::{Fixture, PAIR, PLACE, alice, bob, id, outcome};

fn feature() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[PAIR]);
    fixture.create("feature", "main", &alice());
    fixture
}

fn set_reviewing(fixture: &Fixture, reviewing: Reviewing, allow: &BTreeSet<SafeguardKind>) -> String {
    outcome(fixture.cabaret.set_reviewing(&id("feature"), reviewing, allow), |()| {
        format!("reviewing: {}", fixture.snapshot("feature").reviewing)
    })
}

#[test]
fn new_change_is_up_for_review_by_no_one() {
    let fixture = feature();
    expect!["none"].assert_eq(&fixture.snapshot("feature").reviewing.to_string());
}

#[test]
fn owner_sets_any_state() {
    let fixture = feature();
    let mut out = Vec::new();
    for reviewing in [Reviewing::Owners, Reviewing::All, Reviewing::None] {
        out.push(set_reviewing(&fixture, reviewing, &BTreeSet::from([SafeguardKind::FewOwners])));
    }
    expect!["reviewing: owners; reviewing: all; reviewing: none"].assert_eq(&out.join("; "));
}

#[test]
fn review_by_all_with_few_owners_refuses_unless_allowed() {
    let fixture = feature();
    expect!["refused: it has fewer owners (1) than the 2 it is to have"].assert_eq(&set_reviewing(
        &fixture,
        Reviewing::All,
        &BTreeSet::new(),
    ));
    expect!["reviewing: all"].assert_eq(&set_reviewing(
        &fixture,
        Reviewing::All,
        &BTreeSet::from([SafeguardKind::FewOwners]),
    ));
}

#[test]
fn review_by_all_with_enough_owners_needs_no_allowing() {
    let fixture = feature();
    fixture.cabaret.add_owner(&id("feature"), &bob()).unwrap();
    expect!["reviewing: all"].assert_eq(&set_reviewing(&fixture, Reviewing::All, &BTreeSet::new()));
}

#[test]
fn setting_same_state_writes_nothing() {
    let fixture = feature();
    fixture.request_review("feature");
    let head = fixture.log_head("feature");
    fixture.request_review("feature");
    assert_eq!(fixture.log_head("feature"), head);
}

#[test]
fn non_owner_refuses_unless_allowed() {
    let fixture = feature();
    fixture.cabaret.set_owners(&id("feature"), &[bob()].into(), &BTreeSet::new()).unwrap();
    expect!["refused: you (alice@example.com) are not an owner (owners: bob@example.com)"].assert_eq(&set_reviewing(
        &fixture,
        Reviewing::Owners,
        &BTreeSet::new(),
    ));
    let allow = BTreeSet::from([SafeguardKind::NonOwner]);
    expect!["reviewing: owners"].assert_eq(&set_reviewing(&fixture, Reviewing::Owners, &allow));
}

#[test]
fn widening_steps_from_none_to_owners_to_all_then_fails() {
    let fixture = feature();
    fixture.cabaret.add_owner(&id("feature"), &bob()).unwrap();
    let out: Vec<String> = (0..3)
        .map(|_| match fixture.cabaret.widen_reviewing(&id("feature"), &BTreeSet::new()) {
            Ok(reviewing) => reviewing.to_string(),
            Err(error) => format!("error: {error:?}"),
        })
        .collect();
    expect!["owners; all; error: feature is already up for review by all"].assert_eq(&out.join("; "));
}

#[test]
fn widening_to_all_keeps_its_safeguards() {
    let fixture = feature();
    fixture.request_review("feature");
    expect!["refused: it has fewer owners (1) than the 2 it is to have"]
        .assert_eq(&format!("{:?}", fixture.cabaret.widen_reviewing(&id("feature"), &BTreeSet::new()).unwrap_err()));
}

/// `feature` with a file for its owners to review.
fn written() -> Fixture {
    let fixture = feature();
    fixture.commit("feature", &[("feature.txt", "feature\n")]);
    fixture
}

fn act_as(fixture: &mut Fixture, identity: &Identity) { fixture.cabaret.set_config(Scope::Local, identity).unwrap(); }

fn reviewing(fixture: &Fixture) -> String { fixture.snapshot("feature").reviewing.to_string() }

#[test]
fn owners_endorsement_opens_review_by_owners() {
    let fixture = written();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    expect!["owners"].assert_eq(&reviewing(&fixture));
}

#[test]
fn enough_owners_done_open_review_by_all() {
    let mut fixture = written();
    fixture.cabaret.add_owner(&id("feature"), &bob()).unwrap();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    expect!["owners"].assert_eq(&reviewing(&fixture));
    act_as(&mut fixture, &bob());
    fixture.mark_all("feature");
    expect!["owners"].assert_eq(&reviewing(&fixture));
    fixture.endorse("feature");
    expect!["all"].assert_eq(&reviewing(&fixture));
}

/// As the sync that imported the approval does once it has the change's branch.
#[test]
fn last_owners_approval_on_forge_opens_review_by_all() {
    let fixture = written();
    let carol = Identity("github:carol".into());
    fixture.cabaret.add_owner(&id("feature"), &carol).unwrap();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    let approved = ForgeEvent {
        id: "approved".parse().unwrap(),
        place: PLACE,
        author: carol.clone(),
        by_app: false,
        time: 20,
        actions: vec![
            LogAction::MarkAll { reviewer: carol.clone(), revision: fixture.tip("feature") },
            LogAction::Endorse { endorser: carol },
        ],
    };
    fixture.cabaret.import_forge_events(&id("feature"), &[approved]).unwrap();
    expect!["owners"].assert_eq(&reviewing(&fixture));
    fixture.cabaret.open_endorsed(&id("feature")).unwrap();
    expect!["all"].assert_eq(&reviewing(&fixture));
}

#[test]
fn marking_alone_never_opens_review_by_all() {
    let mut fixture = written();
    fixture.cabaret.add_owner(&id("feature"), &bob()).unwrap();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    act_as(&mut fixture, &bob());
    fixture.cabaret.endorse(&id("feature"), &BTreeSet::from([SafeguardKind::Unreviewed])).unwrap();
    expect!["owners"].assert_eq(&reviewing(&fixture));
    fixture.mark_all("feature");
    expect!["owners"].assert_eq(&reviewing(&fixture));
}

#[test]
fn review_by_all_outlasts_commit_and_unendorsement() {
    let mut fixture = written();
    fixture.cabaret.add_owner(&id("feature"), &bob()).unwrap();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    act_as(&mut fixture, &bob());
    fixture.mark_all("feature");
    fixture.endorse("feature");
    fixture.commit("feature", &[("feature.txt", "more\n")]);
    expect!["all"].assert_eq(&reviewing(&fixture));
    fixture.cabaret.unendorse(&id("feature")).unwrap();
    expect!["all"].assert_eq(&reviewing(&fixture));
}

#[test]
fn change_narrowed_to_owners_waits_to_be_widened_once_they_finish() {
    let mut fixture = written();
    fixture.commit(
        "feature",
        &[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**\"]\nblock = \"carol@example.com\"\n")],
    );
    fixture.cabaret.add_owner(&id("feature"), &bob()).unwrap();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    act_as(&mut fixture, &bob());
    fixture.mark_all("feature");
    fixture.endorse("feature");
    expect!["all"].assert_eq(&reviewing(&fixture));

    set_reviewing(&fixture, Reviewing::Owners, &BTreeSet::new());
    fixture.commit("feature", &[("feature.txt", "rewritten\n")]);
    fixture.mark_all("feature");
    act_as(&mut fixture, &alice());
    fixture.mark_all("feature");
    expect!["owners"].assert_eq(&reviewing(&fixture));
    let page = fixture.cabaret.show_text(&id("feature")).unwrap().to_string();
    expect!["[!v] request review"].assert_eq(page.lines().find_map(|line| line.strip_prefix("Next step: ")).unwrap());
    expect!["reviewing: all"].assert_eq(&set_reviewing(&fixture, Reviewing::All, &BTreeSet::new()));
}

#[test]
fn unendorsement_leaves_review_by_owners() {
    let fixture = written();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    fixture.cabaret.unendorse(&id("feature")).unwrap();
    expect!["owners"].assert_eq(&reviewing(&fixture));
}

#[test]
fn change_narrowed_to_no_one_stays_so_through_marks() {
    let fixture = written();
    fixture.mark_all("feature");
    fixture.endorse("feature");
    set_reviewing(&fixture, Reviewing::None, &BTreeSet::new());
    fixture.commit("feature", &[("feature.txt", "more\n")]);
    fixture.mark_all("feature");
    expect!["none"].assert_eq(&reviewing(&fixture));
}

/// `feature`, which its lone owner is done with, on a `main` asking for as many owners as each.
#[test]
fn change_has_as_many_owners_as_it_or_its_parent_asks() {
    let mut out = String::new();
    for (parent, own) in [(1, 1), (1, 2), (2, 1)] {
        let config = |owners| format!("minimum-owners = {owners}\n");
        let fixture = Fixture::new();
        fixture.root("main", &[(".cabaret/config.toml", &config(parent))]);
        fixture.create("feature", "main", &alice());
        fixture.commit("feature", &[(".cabaret/config.toml", &config(own)), ("feature.txt", "feature\n")]);
        fixture.mark_all("feature");
        fixture.endorse("feature");
        let left: Vec<_> =
            fixture.cabaret.review_left(&id("feature")).unwrap().iter().map(ToString::to_string).collect();
        writeln!(out, "main {parent}, feature {own}: up for review by {}; {left:?}", reviewing(&fixture)).unwrap();
    }
    expect![[r#"
        main 1, feature 1: up for review by all; []
        main 1, feature 2: up for review by owners; ["it has fewer owners (1) than the 2 it is to have"]
        main 2, feature 1: up for review by owners; ["it has fewer owners (1) than the 2 it is to have"]
    "#]]
    .assert_eq(&out);
}

#[test]
fn malformed_config_fails_naming_it() {
    let fixture = written();
    fixture.commit("feature", &[(".cabaret/config.toml", "owners = 1\n")]);
    fixture.mark_all("feature");
    let endorsed = fixture.cabaret.endorse(&id("feature"), &BTreeSet::new());
    expect![[r#"
        .cabaret/config.toml: TOML parse error at line 1, column 1
          |
        1 | owners = 1
          | ^^^^^^
        unknown field `owners`, expected `minimum-owners` or `delete-archived-after-days`
    "#]]
    .assert_eq(&format!("{:?}", endorsed.unwrap_err()));
}
