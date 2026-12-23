//! Submodules as revisions record them: by a commit this repository need not hold.

use std::collections::BTreeSet;

use cabaret_lib::DiffView;
use expect_test::expect;

use super::fixture::{Fixture, alice, id};

const OLD: &str = "1111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222";

/// `change` moving the submodule `lib` that `main` has from [`OLD`] to [`NEW`].
fn bumped() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("main.txt", "main\n")]);
    fixture.bump("main", "lib", OLD);
    fixture.create("change", "main", &alice());
    fixture.bump("change", "lib", NEW);
    fixture
}

#[test]
fn bump_reads_as_a_modified_file() {
    let fixture = bumped();
    let files = fixture.cabaret.view_files(&id("change"), DiffView::Review, &[]).unwrap();
    expect![[r#"[Modified { path: "lib" }]"#]].assert_eq(&format!("{files:?}"));
    let text = |change| fixture.text(fixture.tip(change), "lib").unwrap();
    expect![[r"
        Subproject commit 1111111111111111111111111111111111111111
        Subproject commit 2222222222222222222222222222222222222222
    "]]
    .assert_eq(&(text("main") + &text("change")));
}

#[test]
fn conflicting_bumps_keep_the_changes_own() {
    let fixture = bumped();
    fixture.bump("main", "lib", "3333333333333333333333333333333333333333");
    let rebased = fixture.cabaret.rebase(&id("change"), None, &BTreeSet::new()).unwrap();
    expect![[r#"Rebase { merged: {"main"}, conflicts: {"lib"}, remaining: {} }"#]].assert_eq(&format!("{rebased:?}"));
    expect![[r#"
        Subproject commit 2222222222222222222222222222222222222222
    "#]]
    .assert_eq(&fixture.text(fixture.tip("change"), "lib").unwrap());
}

#[test]
fn bump_is_marked_reviewed() {
    let fixture = bumped();
    fixture.mark_all("change");
    expect!["[]"]
        .assert_eq(&format!("{:?}", fixture.cabaret.view_files(&id("change"), DiffView::Review, &[]).unwrap()));
}
