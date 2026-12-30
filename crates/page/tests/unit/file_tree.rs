use cabaret_page::FileTree;
use cabaret_types::{ChangedFile, LineCounts, RepoPath};
use expect_test::expect;

fn render(paths: &[&str]) -> String {
    let files: Vec<_> =
        paths.iter().map(|path| (ChangedFile::Modified { path: path.parse().unwrap() }, None)).collect();
    FileTree::new(&files).to_string()
}

#[test]
fn a_lone_path_is_one_row() {
    expect![""].assert_eq(&render(&[]));
    expect![["○ src/parser/tokens.rs\n"]].assert_eq(&render(&["src/parser/tokens.rs"]));
}

#[test]
fn nested_branches_keep_continuations() {
    let page =
        render(&["z.txt", "src/z.rs", "src/a/二.rs", "src/a/一.rs", "src/a/deep/file.rs", "src/a/deep/other.rs"]);
    expect![[r#"
        ○ z.txt
        ◌ src/
        ├─○ z.rs
        ╰─◌ a/
          ├─○ 二.rs
          ├─○ 一.rs
          ╰─◌ deep/
            ├─○ file.rs
            ╰─○ other.rs
    "#]]
    .assert_eq(&page);
}

#[test]
fn deleted_file_can_be_replaced_by_a_directory() {
    let files =
        [(ChangedFile::Deleted { path: path("item") }, None), (ChangedFile::Added { path: path("item/child") }, None)];
    let page = FileTree::new(&files).to_string();
    expect![[r#"
        ○ item
        ◌ item/
        ╰─○ child
    "#]]
    .assert_eq(&page);
}

fn path(path: &str) -> RepoPath { path.parse().unwrap() }

#[test]
fn mixed_changes_show_status_and_sources_under_the_destination() {
    let files = [
        ChangedFile::Renamed { from: path("old/tokens.rs"), path: path("src/parser/tokens.rs") },
        ChangedFile::Copied { from: path("shared/helper.rs"), path: path("src/parser/helper.rs") },
        ChangedFile::Renamed { from: path("src/parser/old.rs"), path: path("src/parser/new.rs") },
        ChangedFile::Added { path: path("src/parser/added.rs") },
        ChangedFile::Deleted { path: path("src/parser/deleted.rs") },
        ChangedFile::Modified { path: path("src/parser/modified.rs") },
    ]
    .map(|file| (file, None));
    let page = FileTree::new(&files).to_string();
    expect![[r#"
        ◌ src/parser/
        ├─○ tokens.rs ← moved from old/tokens.rs
        ├─○ helper.rs ← copied from shared/helper.rs
        ├─○ new.rs ← moved from old.rs
        ├─○ added.rs
        ├─○ deleted.rs
        ╰─○ modified.rs
    "#]]
    .assert_eq(&page);
}

#[test]
fn counts_show_on_files_and_sum_over_text_files_in_folders() {
    let text = |added, removed| Some(LineCounts::Text { added, removed });
    let files = [
        (ChangedFile::Modified { path: path("README.md") }, text(0, 0)),
        (ChangedFile::Added { path: path("src/new.rs") }, text(12, 0)),
        (ChangedFile::Modified { path: path("src/lib.rs") }, text(3, 5)),
        (ChangedFile::Renamed { from: path("src/old.png"), path: path("src/logo.png") }, Some(LineCounts::Binary)),
        (ChangedFile::Added { path: path("assets/icon.png") }, Some(LineCounts::Binary)),
    ];
    let page = FileTree::new(&files).to_string();
    expect![[r#"
        ○ README.md
        ◌ src/ +15 -5
        ├─○ new.rs +12
        ├─○ lib.rs +3 -5
        ╰─○ logo.png binary ← moved from old.png
        ○ assets/icon.png binary
    "#]]
    .assert_eq(&page);
}
