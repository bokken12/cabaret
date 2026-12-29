//! The review check: what a change's forge change is told of whether its review lets it land.

use expect_test::{Expect, expect};

use super::fixture::{Fixture, PAIR, alice, id};

/// `child` on the root `main`, owned by alice, adding a file.
fn child() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture
}

/// The check of `change` as a forge change whose head is the change's tip.
fn check(fixture: &Fixture, change: &str, expected: &Expect) {
    let status = fixture.cabaret.review_check(&id(change), fixture.tip(change)).unwrap();
    expected.assert_eq(&format!("{status:?}"));
}

#[test]
fn waits_on_review_then_passes() {
    let fixture = child();
    check(
        &fixture,
        "child",
        &expect![[
            r#"Some(CommitStatus { state: Pending, description: "files left to review by: alice@example.com; owners not yet endorsed: alice@example.com" })"#
        ]],
    );
    fixture.mark_all("child");
    fixture.endorse("child");
    check(
        &fixture,
        "child",
        &expect![[r#"Some(CommitStatus { state: Success, description: "reviewed and endorsed" })"#]],
    );
}

#[test]
fn broken_obligations_fail() {
    let fixture = child();
    fixture.commit("child", &[(".cabaret/obligations.toml", "[[rule]\n")]);
    fixture.mark_all("child");
    fixture.endorse("child");
    check(
        &fixture,
        "child",
        &expect![[
            r#"Some(CommitStatus { state: Failure, description: "broken obligations in .cabaret/obligations.toml" })"#
        ]],
    );
}

#[test]
fn change_that_cannot_land_says_why() {
    let fixture = child();
    fixture.archive("child");
    check(&fixture, "child", &expect![[r#"Some(CommitStatus { state: Error, description: "child is archived" })"#]]);
}

#[test]
fn says_nothing_of_a_head_its_branch_is_not_at() {
    let fixture = child();
    let pushed = fixture.tip("child");
    fixture.commit("child", &[("child.txt", "more\n")]);
    expect!["None"].assert_eq(&format!("{:?}", fixture.cabaret.review_check(&id("child"), pushed).unwrap()));
    fixture.branch("logless", "main");
    check(&fixture, "logless", &expect!["None"]);
}

#[test]
fn lone_owner_done_with_it_is_told_it_has_too_few() {
    let fixture = Fixture::new();
    fixture.root("main", &[PAIR]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.mark_all("child");
    fixture.endorse("child");
    check(
        &fixture,
        "child",
        &expect![[
            r#"Some(CommitStatus { state: Pending, description: "it has fewer owners (1) than the 2 it is to have" })"#
        ]],
    );
}
