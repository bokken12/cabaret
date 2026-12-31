//! Both sides of each file a change's view diffs, as of the tip they were read at.

use std::{collections::BTreeSet, fmt::Write, fs};

use cabaret_lib::{ChangeAt, Contents, DiffView, Diffed, DiffedFile, FileDiff, Pathspec, RepoPath, RevisionId};
use expect_test::expect;
use nonempty_collections::nebts;

use super::{
    fixture::{Fixture, alice, id, short_id},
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
pub fn edited(files: &[(&str, &str)], edits: &[(&str, &str)]) -> Fixture {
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
    fixture.cabaret.create(&id("both"), "both", &nebts![id("left"), id("right")], &alice(), &short_id()).unwrap();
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
    expect![""].assert_eq(&sides(&fixture, "both", DiffView::Diff));
    expect![""].assert_eq(&sides(&fixture, "both", DiffView::Review));
}

#[test]
fn change_on_conflicting_parents_diffs_resolution_against_conflict() {
    let fixture = on_conflicting_parents();
    fixture.commit("both", &[("file.txt", "left and right\n")]);
    expect![[r#"
        Modified { path: "file.txt" }
          before:
            <<<<<<< both
            left
            ||||||| base
            main
            =======
            right
            >>>>>>> right
          after:
            left and right
    "#]]
    .assert_eq(&sides(&fixture, "both", DiffView::Diff));
}

#[test]
fn rebase_into_conflict_after_mark_leaves_nothing_to_review() {
    let fixture = rebased_into_conflict();
    expect![""].assert_eq(&sides(&fixture, "change", DiffView::Review));
}

#[test]
fn resolution_after_rebase_into_conflict_is_reviewed_against_conflict() {
    let fixture = rebased_into_conflict();
    fixture.commit("change", &[("file.txt", "change and main2\n")]);
    expect![[r#"
        Modified { path: "file.txt" }
          before:
            <<<<<<< change
            change
            ||||||| base
            main
            =======
            main2
            >>>>>>> main
          after:
            change and main2
    "#]]
    .assert_eq(&sides(&fixture, "change", DiffView::Review));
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
    let page = fixture.cabaret.files_text(&id("change"), DiffView::Diff, &[]).unwrap();
    expect![[r#"
        change · changed files

        ○ file.txt +2 -1
        ○ image.png binary
        ○ new.txt +1
        ○ old.txt -1
    "#]]
    .assert_eq(&page);
}

#[test]
fn files_page_skips_counting_lines_of_many_files() {
    let paths: Vec<_> = (0..101).map(|index| format!("{index:03}.txt")).collect();
    let edits: Vec<_> = paths.iter().map(|path| (path.as_str(), "new\n")).collect();
    let fixture = edited(&[], &edits);
    let page = fixture.cabaret.files_text(&id("change"), DiffView::Diff, &[]).unwrap();
    expect![[r#"
        change · changed files

        ○ 000.txt
        ○ 001.txt"#]]
    .assert_eq(&page.lines().take(4).collect::<Vec<_>>().join("\n"));
}

#[test]
fn files_are_in_reading_order_by_the_lines_the_change_adds() {
    let fixture = edited(
        &[("app.rs", "fn main() {}\n"), ("store.rs", "// uses app\n")],
        &[("app.rs", "fn main() { Store::open() }\n"), ("store.rs", "// uses app\nstruct Store;\n")],
    );
    expect![[r#"
        Modified { path: "store.rs" }: "// uses app\n" -> "// uses app\nstruct Store;\n"
        Modified { path: "app.rs" }: "fn main() {}\n" -> "fn main() { Store::open() }\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "change", DiffView::Diff, &["*"]));
    let files = fixture.cabaret.view_files(&id("change"), DiffView::Diff, &[]).unwrap();
    expect![[r#"["store.rs", "app.rs"]"#]]
        .assert_eq(&format!("{:?}", files.iter().map(|file| file.path().to_string()).collect::<Vec<_>>()));
}

#[test]
fn files_come_with_their_hunks_until_reviewed() {
    let fixture = edited(
        &[("file.txt", "1\n2\n3\n4\n5\n6\n"), ("old.txt", "a\nb\nc\nd\n")],
        &[
            ("file.txt", "1\n2\n3\n4\n5\nsix"),
            ("new.txt", "a\nb\nc\nd\n"),
            ("data", "\0"),
            ("large", &"x".repeat(9 << 20)),
        ],
    );
    fixture.remove("change", &["old.txt"]);
    let change = id("change");
    let diffed = |paths: &[&str]| {
        let paths: Vec<_> = paths.iter().map(|path| path.parse().unwrap()).collect();
        let Diffed { tip, files, .. } =
            fixture.cabaret.diffed(ChangeAt::from(&*change), DiffView::Review, &paths).unwrap();
        assert_eq!(tip, fixture.tip("change"));
        files.iter().fold(String::new(), |mut out, DiffedFile { file, contents }| {
            writeln!(out, "{file:?}\n{contents:?}").unwrap();
            out
        })
    };
    // `old.txt` is only where `new.txt` came from.
    let mut out = diffed(&["large", "file.txt", "new.txt", "old.txt", "data"]);
    fixture.cabaret.mark(&*change, &["file.txt".parse().unwrap()], None).unwrap();
    out += "marked\n";
    out += &diffed(&["file.txt", "data"]);
    expect![[r#"
        Added { path: "large" }
        Large
        Modified { path: "file.txt" }
        Text { before: "1\n2\n3\n4\n5\n6\n", after: "1\n2\n3\n4\n5\nsix", hunks: "@@ -3,4 +3,4 @@\n 3\n 4\n 5\n-6\n+six\n\\ No newline at end of file\n", crs: [] }
        Renamed { from: "old.txt", path: "new.txt" }
        Text { before: "a\nb\nc\nd\n", after: "a\nb\nc\nd\n", hunks: "", crs: [] }
        Added { path: "data" }
        Binary
        marked
        Added { path: "data" }
        Binary
    "#]].assert_eq(&out);
}

/// Seen by the change's owner, with one from its parent, and more uncommitted.
#[test]
fn a_diffed_file_has_each_cr_the_change_adds_as_it_stands_to_the_reader() {
    let inherited = "// CR: inherited\n";
    let committed = format!("{inherited}let é = 1; // CR(bob@example.com): own\n// CR-soon: later\n");
    let fixture = edited(&[("file.rs", inherited), ("other.rs", "")], &[("file.rs", &committed), ("other.rs", "//\n")]);
    let change = id("change");
    let workspace = fixture.cabaret.workspace_add(&change, None).unwrap();
    let saved = format!("// CR(alice@example.com for bob@example.com): saved\n{committed}");
    fs::write(workspace.join("file.rs"), saved).unwrap();
    let mut out = String::new();
    for view in [DiffView::Diff, DiffView::Workspace] {
        let paths = ["file.rs", "other.rs"].map(|path| path.parse().unwrap());
        writeln!(out, "{view}").unwrap();
        for DiffedFile { file, contents } in
            fixture.cabaret.diffed(ChangeAt::from(&*change), view, &paths).unwrap().files
        {
            let Contents::Text { crs, .. } = contents else { panic!("{file:?} is text") };
            writeln!(out, "{}", file.path()).unwrap();
            for cr in crs {
                writeln!(out, "  {cr:?}").unwrap();
            }
        }
    }
    expect![[r#"
        diff
        file.rs
          DiffedCr { line: 2, marker: 14..33, standing: Yours }
          DiffedCr { line: 3, marker: 3..10, standing: Later }
        other.rs
        workspace
        file.rs
          DiffedCr { line: 1, marker: 3..44, standing: Others }
          DiffedCr { line: 3, marker: 14..33, standing: Yours }
          DiffedCr { line: 4, marker: 3..10, standing: Later }
    "#]]
    .assert_eq(&out);
}
