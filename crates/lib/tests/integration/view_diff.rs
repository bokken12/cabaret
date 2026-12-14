//! Both sides of each file a change's view diffs, as of the tip they were read at.

use std::{collections::BTreeSet, fmt::Write};

use cabaret_lib::{DiffView, FileDiff, Pathspec, RepoPath, RevisionId, Route};
use expect_test::expect;
use nonempty_collections::nebts;

use super::{
    fixture::{Fixture, alice, id},
    workspace::two_changes,
};

pub fn view_diff(fixture: &Fixture, change: &str, view: DiffView, pathspecs: &[&str]) -> String {
    let pathspecs: Vec<Pathspec> = pathspecs.iter().map(|spec| spec.parse().unwrap()).collect();
    let diff = fixture.cabaret.view_diff(&id(change), view, &pathspecs).unwrap();
    assert_eq!(diff.tip, fixture.tip(change));
    let side = |revision: Option<RevisionId>, path: &RepoPath| match revision {
        Some(revision) => format!("{:?}", fixture.text(revision, path.as_ref()).unwrap()),
        None => "absent".to_owned(),
    };
    let mut out = String::new();
    for FileDiff { file, before, after } in &diff.files {
        writeln!(out, "{file:?}: {} -> {}", side(*before, file.source()), side(*after, file.path())).unwrap();
    }
    out
}

/// `change` makes `edits` on top of a parent `main` holding `files`.
fn edited(files: &[(&str, &str)], edits: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", files);
    fixture.create("change", "main", &alice());
    fixture.commit("change", edits);
    fixture
}

#[test]
fn modified_added_and_deleted() {
    let fixture =
        edited(&[("file.txt", "before\n"), ("old.txt", "old\n")], &[("file.txt", "after\n"), ("new.txt", "new\n")]);
    fixture.remove("change", &["old.txt"]);
    expect![[r#"
        Modified { path: "file.txt" }: "before\n" -> "after\n"
        Added { path: "new.txt" }: absent -> "new\n"
        Deleted { path: "old.txt" }: "old\n" -> absent
    "#]]
    .assert_eq(&view_diff(&fixture, "change", DiffView::Diff, &["*"]));
}

#[test]
fn renamed_reads_each_side_at_its_own_path() {
    let fixture = edited(&[("old.txt", "1\n2\n3\n4\n")], &[("new.txt", "1\n2\n3\nfour\n")]);
    fixture.remove("change", &["old.txt"]);
    expect![[r#"
        Renamed { from: "old.txt", path: "new.txt" }: "1\n2\n3\n4\n" -> "1\n2\n3\nfour\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "change", DiffView::Diff, &["*"]));
}

#[test]
fn pathspecs_narrow() {
    let fixture = edited(&[], &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    expect![[r#"
        Added { path: "b.txt" }: absent -> "b\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "change", DiffView::Diff, &["b.txt"]));
    expect![[r#""#]].assert_eq(&view_diff(&fixture, "change", DiffView::Diff, &["c.txt"]));
}

#[test]
fn review_reads_each_file_from_where_it_was_marked() {
    let fixture = edited(&[("a.txt", "a\n"), ("b.txt", "b\n")], &[("a.txt", "a2\n"), ("b.txt", "b2\n")]);
    fixture.cabaret.mark(&id("change"), &["a.txt".parse().unwrap()], None).unwrap();
    fixture.commit("change", &[("a.txt", "a3\n"), ("b.txt", "b3\n")]);
    expect![[r#"
        Modified { path: "a.txt" }: "a2\n" -> "a3\n"
        Modified { path: "b.txt" }: "b\n" -> "b3\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "change", DiffView::Review, &["*"]));
}

/// Each file `change`'s `view` diffs with both sides written out a line apiece, for diffs whose
/// sides span lines.
fn sides(fixture: &Fixture, change: &str, view: DiffView) -> String {
    let diff = fixture.cabaret.view_diff(&id(change), view, &[]).unwrap();
    let mut out = String::new();
    for FileDiff { file, before, after } in &diff.files {
        writeln!(out, "{file:?}").unwrap();
        for (side, revision, path) in [("before", before, file.source()), ("after", after, file.path())] {
            writeln!(out, "  {side}:").unwrap();
            for line in revision.and_then(|revision| fixture.text(revision, path.as_ref())).unwrap_or_default().lines()
            {
                writeln!(out, "    {line}").unwrap();
            }
        }
    }
    out
}

/// `both` is created on `left` and `right`, which change `file.txt` apart from `main`.
fn on_conflicting_parents() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("file.txt", "main\n")]);
    for side in ["left", "right"] {
        fixture.create(side, "main", &alice());
        fixture.commit(side, &[("file.txt", &format!("{side}\n"))]);
    }
    fixture.cabaret.create("both", &nebts![id("left"), id("right")], &alice(), &BTreeSet::new()).unwrap();
<<<<<<< conflict-text-matched
    expect![""].assert_eq(&view_diff(&fixture, "both", DiffView::Diff, &["*"]));
    expect![""].assert_eq(&view_diff(&fixture, "both", DiffView::Review, &["*"]));
||||||| base
    // TODO(joel): the base holds the parents' conflict as a virtual merge base writes it and the
    // tip as creation writes it, so the same conflict reads as a rewrite; both should be empty.
    expect![[r#"
        Modified { path: "file.txt" }: "<<<<<<<<< Temporary merge branch 1\nleft\n=========\nright\n>>>>>>>>> Temporary merge branch 2\n" -> "<<<<<<< both\nleft\n||||||| base\nmain\n=======\nright\n>>>>>>> right\n"
    "#]].assert_eq(&view_diff(&fixture, "both", DiffView::Diff, &["*"]));
    expect![[r#"
        Modified { path: "file.txt" }: "<<<<<<<<< Temporary merge branch 1\nleft\n=========\nright\n>>>>>>>>> Temporary merge branch 2\n" -> "<<<<<<< both\nleft\n||||||| base\nmain\n=======\nright\n>>>>>>> right\n"
    "#]].assert_eq(&view_diff(&fixture, "both", DiffView::Review, &["*"]));
=======
    fixture
}

/// `change` edits `file.txt`, which is marked reviewed and then rebased onto a `main` that
/// edits it apart.
fn rebased_into_conflict() -> Fixture {
    let fixture = edited(&[("file.txt", "main\n")], &[("file.txt", "change\n")]);
    fixture.cabaret.mark(&id("change"), &["file.txt".parse().unwrap()], None).unwrap();
    fixture.commit("main", &[("file.txt", "main2\n")]);
    fixture.cabaret.rebase(&id("change"), None, &BTreeSet::new()).unwrap();
    fixture
}

#[test]
fn change_on_conflicting_parents_starts_with_nothing_to_diff() {
    let fixture = on_conflicting_parents();
    // TODO(joel): the base holds the parents' conflict as a virtual merge base writes it and the
    // tip as creation writes it, so the same conflict reads as a rewrite; both should be empty.
    expect![[r#"
        Modified { path: "file.txt" }
          before:
            <<<<<<<<< Temporary merge branch 1
            left
            =========
            right
            >>>>>>>>> Temporary merge branch 2
          after:
            <<<<<<< both
            left
            ||||||| base
            main
            =======
            right
            >>>>>>> right
    "#]].assert_eq(&sides(&fixture, "both", DiffView::Diff));
    expect![[r#"
        Modified { path: "file.txt" }
          before:
            <<<<<<<<< Temporary merge branch 1
            left
            =========
            right
            >>>>>>>>> Temporary merge branch 2
          after:
            <<<<<<< both
            left
            ||||||| base
            main
            =======
            right
            >>>>>>> right
    "#]].assert_eq(&sides(&fixture, "both", DiffView::Review));
}

#[test]
fn change_on_conflicting_parents_diffs_resolution_against_conflict() {
    let fixture = on_conflicting_parents();
    fixture.commit("both", &[("file.txt", "left and right\n")]);
    // TODO(joel): the base holds the parents' conflict as a virtual merge base writes it, not as
    // creation committed it, which is what the resolution replaced.
    expect![[r#"
        Modified { path: "file.txt" }
          before:
            <<<<<<<<< Temporary merge branch 1
            left
            =========
            right
            >>>>>>>>> Temporary merge branch 2
          after:
            left and right
    "#]].assert_eq(&sides(&fixture, "both", DiffView::Diff));
>>>>>>> conflict-text-witness
}

#[test]
fn rebase_into_conflict_after_mark_leaves_nothing_to_review() {
<<<<<<< conflict-text-matched
    let fixture = edited(&[("file.txt", "main\n")], &[("file.txt", "change\n")]);
    fixture.cabaret.mark(&id("change"), &["file.txt".parse().unwrap()], None).unwrap();
    fixture.commit("main", &[("file.txt", "main2\n")]);
    fixture.cabaret.rebase(&id("change"), None, &BTreeSet::new()).unwrap();
    expect![""].assert_eq(&view_diff(&fixture, "change", DiffView::Review, &["*"]));
||||||| base
    let fixture = edited(&[("file.txt", "main\n")], &[("file.txt", "change\n")]);
    fixture.cabaret.mark(&id("change"), &["file.txt".parse().unwrap()], None).unwrap();
    fixture.commit("main", &[("file.txt", "main2\n")]);
    fixture.cabaret.rebase(&id("change"), None, &BTreeSet::new()).unwrap();
    // TODO(joel): the reviewed side holds the conflict as a virtual merge base writes it and the
    // tip as the rebase writes it, so the same conflict reads as a rewrite; this should be empty.
    expect![[r#"
        Modified { path: "file.txt" }: "<<<<<<<<< Temporary merge branch 1\nchange\n=========\nmain2\n>>>>>>>>> Temporary merge branch 2\n" -> "<<<<<<< change\nchange\n||||||| base\nmain\n=======\nmain2\n>>>>>>> main\n"
    "#]].assert_eq(&view_diff(&fixture, "change", DiffView::Review, &["*"]));
=======
    let fixture = rebased_into_conflict();
    // TODO(joel): the reviewed side holds the conflict as a virtual merge base writes it and the
    // tip as the rebase writes it, so the same conflict reads as a rewrite; this should be empty.
    expect![[r#"
        Modified { path: "file.txt" }
          before:
            <<<<<<<<< Temporary merge branch 1
            change
            =========
            main2
            >>>>>>>>> Temporary merge branch 2
          after:
            <<<<<<< change
            change
            ||||||| base
            main
            =======
            main2
            >>>>>>> main
    "#]].assert_eq(&sides(&fixture, "change", DiffView::Review));
}

#[test]
fn resolution_after_rebase_into_conflict_is_reviewed_against_conflict() {
    let fixture = rebased_into_conflict();
    fixture.commit("change", &[("file.txt", "change and main2\n")]);
    // TODO(joel): the reviewed side holds the conflict as a virtual merge base writes it, not as
    // the rebase committed it, which is what the resolution replaced.
    expect![[r#"
        Modified { path: "file.txt" }
          before:
            <<<<<<<<< Temporary merge branch 1
            change
            =========
            main2
            >>>>>>>>> Temporary merge branch 2
          after:
            change and main2
    "#]].assert_eq(&sides(&fixture, "change", DiffView::Review));
>>>>>>> conflict-text-witness
}

#[test]
fn workspace_reads_disk_against_tip() {
    let fixture = two_changes();
    fixture.write("one.txt", "one, edited\n");
    expect![[r#"
        Modified { path: "one.txt" }: "one\n" -> "one, edited\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "one", DiffView::Workspace, &["*"]));
}

#[test]
fn workspace_after_side_keeps_what_was_on_disk_when_read() {
    let fixture = two_changes();
    fixture.write("one.txt", "one, edited\n");
    let diff = fixture.cabaret.view_diff(&id("one"), DiffView::Workspace, &[]).unwrap();
    fixture.write("one.txt", "one, edited again\n");
    expect![[r#"Some("one, edited\n")"#]]
        .assert_eq(&format!("{:?}", fixture.text(diff.files[0].after.unwrap(), "one.txt")));
}

#[test]
fn files_page_counts_lines_of_each_diff() {
    let fixture = edited(
        &[("file.txt", "1\n2\n3\n"), ("old.txt", "old\n"), ("image.png", "\0before")],
        &[("file.txt", "1\ntwo\n3\n4\n"), ("new.txt", "new\n"), ("image.png", "\0after")],
    );
    fixture.remove("change", &["old.txt"]);
    let page = fixture.cabaret.files_page(&id("change"), DiffView::Diff, &[]).unwrap();
    expect![[r#"
        change · changed files

        ○ file.txt +2 -1
        ○ image.png binary
        ○ new.txt +1
        ○ old.txt -1
    "#]]
    .assert_eq(&page.to_string());
}

#[test]
fn files_route_puts_tabs_under_heading() {
    let fixture = edited(&[("file.txt", "old\n")], &[("file.txt", "new\n")]);
    let page = fixture.cabaret.page(&Route::Files { view: DiffView::Diff, change: id("change") }).unwrap();
    expect![[r#"
        change · changed files
         ╭──────────┬────────────┬──────────────┬───────────────╮
         │ overview │ [d] diff 1 │ [r] review 1 │ [w] workspace │
        ─┴──────────┘            └──────────────┴───────────────┴─

        ○ file.txt +1 -1
    "#]]
    .assert_eq(&page.to_string());
}

#[test]
fn files_page_skips_counting_lines_of_many_files() {
    let paths: Vec<_> = (0..101).map(|index| format!("{index:03}.txt")).collect();
    let edits: Vec<_> = paths.iter().map(|path| (path.as_str(), "new\n")).collect();
    let fixture = edited(&[], &edits);
    let page = fixture.cabaret.files_page(&id("change"), DiffView::Diff, &[]).unwrap().to_string();
    expect![[r#"
        change · changed files

        ○ 000.txt
        ○ 001.txt"#]]
    .assert_eq(&page.lines().take(4).collect::<Vec<_>>().join("\n"));
}
