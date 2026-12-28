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

/// `change` putting a submodule in place of the directory `lib` that `main` has, files and all.
fn replaced() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("lib/lib.txt", "lib\n"), ("main.txt", "main\n")]);
    fixture.create("change", "main", &alice());
    fixture.bump("change", "lib", NEW);
    fixture
}

#[test]
fn submodule_replaces_a_directory() {
    let fixture = replaced();
    expect![[r#"
        change
          parents main
          owners alice@example.com
          title change
          base main
          diff +lib -lib/lib.txt
    "#]]
    .assert_eq(&fixture.describe("change"));
    expect![[r#"
        change

        Id: change
        Status: open
        Owners: alice@example.com
        Endorsed by: (none)
        Reviewing: none
        Parents: main
        Tip: 9ecbdedadef331da7400678158b3ea0b89146679
        Bases: 9d1f2ddac6e892f4e8583970bee4f177e6e67828
        Workspace: (none)


        Next step: [!v] request review

        (no description)
    "#]]
    .assert_eq(&fixture.cabaret.show_text(&id("change")).unwrap().to_string());
    assert_eq!(fixture.text(fixture.tip("change"), "lib/lib.txt"), None);
}

#[test]
fn submodule_replacing_a_directory_is_rebased() {
    let fixture = replaced();
    fixture.commit("main", &[("main.txt", "grown\n")]);
    let rebased = fixture.cabaret.rebase(&id("change"), None, &BTreeSet::new()).unwrap();
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]].assert_eq(&format!("{rebased:?}"));
}
