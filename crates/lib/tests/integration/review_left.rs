//! What of review keeps a change from landing, as its forge is told: the same whoever asks.

use cabaret_lib::Scope;
use expect_test::{Expect, expect};

use super::fixture::{Fixture, alice, bob, id};

const BLOCKING: (&str, &str) =
    (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n");

/// `mid` lands into the root `main` and `child` into `mid`. Alice owns both, and bob is obliged
/// on the schema `child` adds.
fn stack() -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[BLOCKING]);
    fixture.create("mid", "main", &alice());
    fixture.commit("mid", &[("mid.txt", "mid\n")]);
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[("schema.sql", "create\n")]);
    fixture
}

fn check(fixture: &Fixture, change: &str, expected: &Expect) {
    let left = match fixture.cabaret.review_left(&id(change)) {
        Ok(left) => left.iter().map(|safeguard| safeguard.to_string() + "\n").collect(),
        Err(error) => format!("error: {error:?}\n"),
    };
    expected.assert_eq(&left);
}

fn review(fixture: &Fixture, change: &str) {
    fixture.mark_all(change);
    fixture.endorse(change);
}

#[test]
fn names_each_thing_left_until_none_is() {
    let mut fixture = stack();
    check(
        &fixture,
        "child",
        &expect![[r#"
            files left to review by: alice@example.com, bob@example.com
            owners not yet endorsed: alice@example.com
            files of “mid” left to review by: alice@example.com
        "#]],
    );
    review(&fixture, "child");
    review(&fixture, "mid");
    check(&fixture, "mid", &expect![""]);
    check(
        &fixture,
        "child",
        &expect![[r#"
            files left to review by: bob@example.com
        "#]],
    );
    fixture.review_by_all("child");
    fixture.cabaret.set_config(Scope::Local, &bob()).unwrap();
    fixture.mark_all("child");
    // Bob owns nothing here, which would refuse his landing it but is no part of its review.
    check(&fixture, "child", &expect![""]);
}

#[test]
fn broken_obligations_are_left() {
    let fixture = stack();
    review(&fixture, "mid");
    fixture.commit("child", &[(".cabaret/obligations.toml", "[[rule]\n")]);
    review(&fixture, "child");
    check(
        &fixture,
        "child",
        &expect![[r#"
            files left to review by: bob@example.com
            broken obligations in .cabaret/obligations.toml
        "#]],
    );
}

#[test]
fn change_that_cannot_land_has_no_verdict() {
    let fixture = stack();
    check(
        &fixture,
        "main",
        &expect![[r#"
            error: main cannot land while it has no parents
        "#]],
    );
    fixture.archive("child");
    check(
        &fixture,
        "child",
        &expect![[r#"
            error: child is archived
        "#]],
    );
}
