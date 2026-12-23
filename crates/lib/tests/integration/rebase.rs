//! Rebasing: each parent's tip is merged into the change, and the workspace holding the change
//! follows its branch, keeping its local changes.

use std::{collections::BTreeSet, fs};

use cabaret_lib::{DiffView, safeguard::SafeguardKind};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, id, outcome, worktree};

/// `child` and its parent `main` have each committed since `child` forked.
fn diverged() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("shared.txt", "shared\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.commit("main", &[("main.txt", "main\n")]);
    fixture
}

fn rebase(fixture: &Fixture, change: &str, onto: Option<&str>) -> String {
    rebase_allowing(fixture, change, onto, &BTreeSet::new())
}

fn rebase_allowing(fixture: &Fixture, change: &str, onto: Option<&str>, allow: &BTreeSet<SafeguardKind>) -> String {
    let onto = onto.map(id);
    outcome(fixture.cabaret.rebase(&id(change), onto.as_deref(), allow), |rebase| format!("{rebase:?}"))
}

#[test]
fn parent_merged_into_change() {
    let fixture = diverged();
    fixture.checkout("child");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        child
          workspace main
          parents main
          owners alice@example.com
          title child
          base main
          diff +child.txt
    "#]]
    .assert_eq(&fixture.describe("child"));
    expect![[r#"
        clean
        child.txt "child\n"
        main.txt "main\n"
        shared.txt "shared\n"
    "#]]
    .assert_eq(&fixture.worktree());
    let tip = fixture.tip("child");
    expect!["Rebase { merged: {}, conflicts: {}, remaining: {} }"].assert_eq(&rebase(&fixture, "child", None));
    assert_eq!(fixture.tip("child"), tip);
}

#[test]
fn conflicts_committed_with_markers() {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    fixture.checkout("child");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {"greeting.txt"}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        clean
        greeting.txt "<<<<<<< child\nhi\n||||||| base\nhello\n=======\nhey\n>>>>>>> main\n"
    "#]]
    .assert_eq(&fixture.worktree());
}

#[test]
fn driver_named_by_the_repository_merges() {
    let mut fixture = Fixture::new();
    let merged = ("merged.txt", "hello\n");
    fixture.root(
        "main",
        &[
            (".gitattributes", "merged.txt merge=both\nundefined.txt merge=nobodys\n"),
            merged,
            ("undefined.txt", "hello\n"),
        ],
    );
    fixture.append_config("[merge \"both\"]\n\tdriver = cat %B >> %A\n");
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("merged.txt", "hi\n"), ("undefined.txt", "hi\n")]);
    fixture.commit("main", &[("merged.txt", "hey\n"), ("undefined.txt", "hey\n")]);
    fixture.checkout("child");
    fixture.mark_all("child");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {"undefined.txt"}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        hi
        hey
    "#]]
    .assert_eq(&fixture.text(fixture.tip("child"), "merged.txt").unwrap());
    // The base review is against was merged alike.
    expect!["[]"].assert_eq(&format!("{:?}", fixture.cabaret.view_files(&id("child"), DiffView::Review, &[]).unwrap()));
}

#[test]
fn driver_runs_once_for_a_merge_that_review_makes_again() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[(".gitattributes", "* merge=counted\n"), ("greeting.txt", "hello\n")]);
    let runs = fixture.outside("runs", "");
    fixture.append_config(&format!("[merge \"counted\"]\n\tdriver = echo ran >> {} && cat %B >> %A\n", runs));
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.mark_all("child");
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    rebase(&fixture, "child", None);
    fs::write(&runs, "").unwrap();
    for _ in 0..3 {
        expect!["[]"]
            .assert_eq(&format!("{:?}", fixture.cabaret.view_files(&id("child"), DiffView::Review, &[]).unwrap()));
    }
    expect![["ran\n"]].assert_eq(&fs::read_to_string(&runs).unwrap());
}

#[test]
fn longer_markers_are_conflicts() {
    let fixture = Fixture::new();
    fixture.root("main", &[(".gitattributes", "* conflict-marker-size=9\n"), ("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    fixture.checkout("child");
    rebase(&fixture, "child", None);
    expect![[r#"
        <<<<<<<<< child
        hi
        ||||||||| base
        hello
        =========
        hey
        >>>>>>>>> main
    "#]]
    .assert_eq(&fixture.text(fixture.tip("child"), "greeting.txt").unwrap());
    let again = fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new());
    expect!["Err(refused: conflicts in greeting.txt)"].assert_eq(&format!("{again:?}"));
}

#[test]
fn git_config_does_not_alter_merges() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[("attributed.txt", "hello\n"), ("greeting.txt", "hello\n")]);
    let attributes = fixture.outside("attributes", "attributed.txt merge=mine\n");
    fixture.append_config(&format!(
        "[core]\n\tattributesFile = {attributes}\n[merge]\n\tdefault = mine\n\tconflictStyle = merge\n\
         [merge \"mine\"]\n\tdriver = echo mine > %A\n"
    ));
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("attributed.txt", "hi\n"), ("greeting.txt", "hi\n")]);
    fixture.commit("main", &[("attributed.txt", "hey\n"), ("greeting.txt", "hey\n")]);
    fixture.checkout("child");
    rebase(&fixture, "child", None);
    expect![[r#"
        clean
        attributed.txt "<<<<<<< child\nhi\n||||||| base\nhello\n=======\nhey\n>>>>>>> main\n"
        greeting.txt "<<<<<<< child\nhi\n||||||| base\nhello\n=======\nhey\n>>>>>>> main\n"
    "#]]
    .assert_eq(&fixture.worktree());
}

/// The union driver keeps both sides, so a clean merge shows which attributes were read.
#[test]
fn attributes_are_those_of_the_side_merged_in() {
    let fixture = Fixture::new();
    let union = "*.txt merge=union\n";
    fixture.root("main", &[("a/deep/file.txt", "hello\n"), ("b/file.txt", "hello\n"), ("c/file.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    let hi = [("a/deep/file.txt", "hi\n"), ("b/file.txt", "hi\n"), ("c/file.txt", "hi\n")];
    fixture.commit("child", &hi);
    fixture.commit("child", &[("b/.gitattributes", union)]);
    let hey = [("a/deep/file.txt", "hey\n"), ("b/file.txt", "hey\n"), ("c/file.txt", "hey\n")];
    fixture.commit("main", &hey);
    fixture.commit("main", &[("a/.gitattributes", union)]);
    fixture.write_info_attributes("c/file.txt merge=union\n");
    fixture.checkout("child");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {"b/file.txt", "c/file.txt"}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
}

#[test]
fn conflict_keeps_lines_common_to_both_sides_within_markers() {
    let fixture = Fixture::new();
    fixture.root("main", &[("file.txt", "one\ntwo\nthree\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("file.txt", "one\nsame\nchild\nthree\n")]);
    fixture.commit("main", &[("file.txt", "one\nsame\nmain\nthree\n")]);
    rebase(&fixture, "child", None);
    expect![[r#"
        one
        <<<<<<< child
        same
        child
        ||||||| base
        two
        =======
        same
        main
        >>>>>>> main
        three
    "#]]
    .assert_eq(&fixture.text(fixture.tip("child"), "file.txt").unwrap());
}

#[test]
fn change_without_commits_fast_forwards() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("empty", "main", &alice());
    fixture.commit("main", &[("main.txt", "main\n")]);
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "empty", None));
    assert_eq!(fixture.tip("empty"), fixture.tip("main"));
}

#[test]
fn onto_merges_only_that_parent() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("left", "main", &alice());
    fixture.create("right", "main", &alice());
    fixture.commit("right", &[("right.txt", "right\n")]);
    fixture.create("join", "left", &alice());
    fixture.cabaret.add_parent(&id("join"), &id("right"), &BTreeSet::new()).unwrap();
    fixture.commit("left", &[("left.txt", "left\n")]);
    expect![[r#"Rebase { merged: {"right"}, conflicts: {}, remaining: {} }"#]].assert_eq(&rebase(
        &fixture,
        "join",
        Some("right"),
    ));
    expect![[r#"Rebase { merged: {"left"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "join", None));
}

#[test]
fn conflict_stops_before_next_parent() {
    let fixture = Fixture::new();
    fixture.root("main", &[("file.txt", "original\n")]);
    fixture.create("left", "main", &alice());
    fixture.create("right", "main", &alice());
    fixture.create("join", "left", &alice());
    fixture.cabaret.add_parent(&id("join"), &id("right"), &BTreeSet::new()).unwrap();
    fixture.commit("join", &[("file.txt", "join\n")]);
    fixture.commit("left", &[("file.txt", "left\n")]);
    fixture.commit("right", &[("right.txt", "right\n")]);
    expect![[r#"Rebase { merged: {"left"}, conflicts: {"file.txt"}, remaining: {"right"} }"#]]
        .assert_eq(&rebase(&fixture, "join", None));
    fixture.commit("join", &[("file.txt", "resolved\n")]);
    expect![[r#"Rebase { merged: {"right"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "join", None));
}

#[test]
fn onto_must_be_a_parent() {
    let fixture = diverged();
    fixture.create("other", "main", &alice());
    expect!["error: other is not a parent of child"].assert_eq(&rebase(&fixture, "child", Some("other")));
}

#[test]
fn workspace_keeps_local_changes() {
    let fixture = diverged();
    fixture.checkout("child");
    fixture.write("child.txt", "uncommitted\n");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        dirty
        child.txt "uncommitted\n"
        main.txt "main\n"
        shared.txt "shared\n"
    "#]]
    .assert_eq(&fixture.worktree());
}

#[test]
fn local_changes_conflicting_with_parent_get_markers() {
    let fixture = diverged();
    fixture.checkout("child");
    fixture.commit("main", &[("shared.txt", "from main\n")]);
    fixture.write("shared.txt", "from child\n");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        dirty
        child.txt "child\n"
        main.txt "main\n"
        shared.txt "<<<<<<< local\nfrom child\n||||||| base\nshared\n=======\nfrom main\n>>>>>>> child\n"
    "#]]
    .assert_eq(&fixture.worktree());
}

#[test]
fn staged_changes_stay_on_disk() {
    let fixture = diverged();
    fixture.checkout("child");
    fixture.stage("child.txt", "staged\n");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        dirty
        child.txt "staged\n"
        main.txt "main\n"
        shared.txt "shared\n"
    "#]]
    .assert_eq(&fixture.worktree());
}

#[test]
fn untracked_file_parent_adds_gets_markers() {
    let fixture = diverged();
    fixture.checkout("child");
    fixture.write("main.txt", "untracked\n");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        dirty
        child.txt "child\n"
        main.txt "<<<<<<< local\nuntracked\n||||||| base\n=======\nmain\n>>>>>>> child\n"
        shared.txt "shared\n"
    "#]]
    .assert_eq(&fixture.worktree());
}

#[test]
fn workspace_partway_through_git_merge_refuses() {
    let fixture = diverged();
    fixture.checkout("child");
    fixture.start_git_merge("main");
    let tip = fixture.tip("child");
    expect!["error: workspace main has a git operation in progress: Merge"].assert_eq(&rebase(&fixture, "child", None));
    assert_eq!(fixture.tip("child"), tip);
}

#[test]
fn workspace_with_conflicts_in_index_refuses() {
    let fixture = diverged();
    fixture.checkout("child");
    fixture.stage_conflict("shared.txt", "ours\n");
    let tip = fixture.tip("child");
    expect!["error: workspace main has conflicts in its index"].assert_eq(&rebase(&fixture, "child", None));
    assert_eq!(fixture.tip("child"), tip);
}

#[test]
fn linked_workspace_follows_change() {
    let fixture = diverged();
    fixture.checkout("main");
    let linked = fixture.add_workspace("child");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase(&fixture, "child", None));
    expect![[r#"
        clean
        child.txt "child\n"
        main.txt "main\n"
        shared.txt "shared\n"
    "#]]
    .assert_eq(&worktree(&linked));
}

#[test]
fn non_owner_refuses_unless_allowed() {
    let fixture = diverged();
    fixture.cabaret.set_owners(&id("child"), &[bob()].into(), &BTreeSet::new()).unwrap();
    let tip = fixture.tip("child");
    expect!["refused: you (alice@example.com) are not an owner (owners: bob@example.com)"]
        .assert_eq(&rebase(&fixture, "child", None));
    assert_eq!(fixture.tip("child"), tip);
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]].assert_eq(&rebase_allowing(
        &fixture,
        "child",
        None,
        &BTreeSet::from([SafeguardKind::NonOwner]),
    ));
}

#[test]
fn unfixed_parents_refuse_unless_allowed() {
    let fixture = diverged();
    fixture.create("grandchild", "child", &alice());
    fixture.commit("child", &[("child.txt", "more\n")]);
    fixture.archive("child");
    expect!["refused: its parents need fixing, to main"].assert_eq(&rebase(&fixture, "grandchild", None));
    expect![[r#"Rebase { merged: {"child"}, conflicts: {}, remaining: {} }"#]].assert_eq(&rebase_allowing(
        &fixture,
        "grandchild",
        None,
        &BTreeSet::from([SafeguardKind::UnfixedParents]),
    ));
}

#[test]
fn archived_change_is_error() {
    let fixture = diverged();
    fixture.archive("child");
    expect!["error: child is archived"].assert_eq(&rebase(&fixture, "child", None));
}

#[test]
fn errors_come_before_safeguards() {
    let fixture = diverged();
    fixture.cabaret.set_owners(&id("child"), &[bob()].into(), &BTreeSet::new()).unwrap();
    expect!["error: child is not a parent of child"].assert_eq(&rebase(&fixture, "child", Some("child")));
}

/// `child` has rebased onto `main` into a conflict, and `main` has moved on since.
fn conflicted() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    rebase(&fixture, "child", None);
    fixture.commit("main", &[("main.txt", "main\n")]);
    fixture
}

#[test]
fn conflicted_refuses_unless_allowed() {
    let fixture = conflicted();
    expect!["refused: conflicts in greeting.txt"].assert_eq(&rebase(&fixture, "child", None));
    let allow = BTreeSet::from([SafeguardKind::Conflicted]);
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&rebase_allowing(&fixture, "child", None, &allow));
}

#[test]
fn conflicted_parent_refuses_unless_allowed() {
    let fixture = conflicted();
    fixture.create("grandchild", "child", &alice());
    fixture.commit("grandchild", &[("grandchild.txt", "grandchild\n")]);
    fixture.commit("child", &[("child.txt", "child\n")]);
    expect!["refused: “child” has conflicts in greeting.txt"].assert_eq(&rebase(&fixture, "grandchild", None));
    let allow = BTreeSet::from([SafeguardKind::ParentConflicted]);
    expect![[r#"Rebase { merged: {"child"}, conflicts: {}, remaining: {} }"#]].assert_eq(&rebase_allowing(
        &fixture,
        "grandchild",
        None,
        &allow,
    ));
}
