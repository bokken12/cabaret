//! Which of a diff's files are read first.

use cabaret_types::{RepoPath, reading_order};
use expect_test::{Expect, expect};

/// The reading order of `files`, as path and the text its diff adds.
fn check(files: &[(&str, &str)], expected: &Expect) {
    let files = files.iter().map(|(path, added)| (path.parse::<RepoPath>().unwrap(), (*added).to_owned())).collect();
    let order: Vec<String> = reading_order(files, |path| path).iter().map(|path| format!("{path}\n")).collect();
    expected.assert_eq(&order.concat());
}

#[test]
fn unmentioned_files_go_by_name_within_their_folders() {
    check(
        &[("z.txt", ""), ("src/z.rs", ""), ("src/a/two.rs", ""), ("a.rs", ""), ("src/a/one.rs", "")],
        &expect![[r#"
            a.rs
            src/a/one.rs
            src/a/two.rs
            src/z.rs
            z.txt
        "#]],
    );
}

#[test]
fn file_follows_those_it_mentions_however_they_spell_it() {
    check(
        &[
            ("src/app.rs", "use crate::changed_file::ChangedFile;\nlet tree = FileTree::new();\n"),
            ("src/changed_file.rs", "pub enum ChangedFile {}\n"),
            ("src/file-tree.ts", "import { ChangedFile } from './changed-file';\n"),
            ("src/zebra.rs", "// nothing to do with the others\n"),
        ],
        &expect![[r#"
            src/changed_file.rs
            src/file-tree.ts
            src/app.rs
            src/zebra.rs
        "#]],
    );
}

#[test]
fn what_is_mentioned_is_pulled_up_to_just_before_its_first_mention() {
    check(
        &[("alpha.rs", "Zebra, Yak"), ("beta.rs", ""), ("gamma.rs", "Yak"), ("yak.rs", "Zebra"), ("zebra.rs", "")],
        &expect![[r#"
            zebra.rs
            yak.rs
            alpha.rs
            beta.rs
            gamma.rs
        "#]],
    );
}

#[test]
fn data_mentions_nothing() {
    let weights = "zebra ".repeat(200_000);
    check(
        &[("model.onnx", &weights), ("zebra.rs", "")],
        &expect![[r#"
            model.onnx
            zebra.rs
        "#]],
    );
}

#[test]
fn mention_across_folders_orders_the_folders() {
    check(
        &[
            ("crates/lib/src/sync.rs", "use cabaret_types::Pathspec;\n"),
            ("crates/lib/src/workspace.rs", ""),
            ("crates/types/src/pathspec.rs", ""),
            ("crates/types/src/revision.rs", ""),
            ("crates/page/src/home.rs", ""),
        ],
        &expect![[r#"
            crates/types/src/pathspec.rs
            crates/types/src/revision.rs
            crates/lib/src/sync.rs
            crates/lib/src/workspace.rs
            crates/page/src/home.rs
        "#]],
    );
}

#[test]
fn folder_is_mentioned_by_its_own_name() {
    check(
        &[("src/app.rs", "mod storage;\n"), ("src/storage/disk.rs", ""), ("src/storage/mod.rs", "mod disk;\n")],
        &expect![[r#"
            src/storage/disk.rs
            src/storage/mod.rs
            src/app.rs
        "#]],
    );
}

#[test]
fn files_mentioning_each_other_stay_in_name_order() {
    check(
        &[("b.rs", "use alpha;\n"), ("alpha.rs", "use beta;\n"), ("beta.rs", "use alpha;\n")],
        &expect![[r#"
            alpha.rs
            beta.rs
            b.rs
        "#]],
    );
}

#[test]
fn tests_come_last_and_are_never_what_is_mentioned() {
    check(
        &[("tests/store.rs", "Store::open()"), ("src/store.rs", "struct Store;"), ("build.rs", "")],
        &expect![[r#"
            build.rs
            src/store.rs
            tests/store.rs
        "#]],
    );
    check(
        &[("store_test.go", ""), ("zebra.go", ""), ("store.go", "")],
        &expect![[r#"
            store.go
            zebra.go
            store_test.go
        "#]],
    );
    check(
        &[("tests/log.rs", ""), ("src/store.rs", "log::info!()"), ("src/log.rs", "")],
        &expect![[r#"
            src/log.rs
            src/store.rs
            tests/log.rs
        "#]],
    );
}

#[test]
fn interface_comes_before_what_shares_its_name() {
    check(
        &[("store.ml", ""), ("store.mli", ""), ("api.ts", ""), ("api.d.ts", ""), ("store_test.ml", "")],
        &expect![[r#"
            api.d.ts
            api.ts
            store.mli
            store.ml
            store_test.ml
        "#]],
    );
}

#[test]
fn siblings_sharing_a_name_are_mentioned_together() {
    check(
        &[("src/app.c", "#include \"store.h\"\n"), ("src/store.c", "#include \"store.h\"\n"), ("src/store.h", "")],
        &expect![[r#"
            src/store.h
            src/store.c
            src/app.c
        "#]],
    );
}

#[test]
fn name_shared_across_folders_and_names_every_project_has_mention_nothing() {
    check(
        &[
            ("a/app.rs", "use config; mod lib; fn main() {}"),
            ("a/config.rs", ""),
            ("b/config.rs", ""),
            ("b/lib.rs", ""),
            ("b/main.rs", ""),
        ],
        &expect![[r#"
            a/app.rs
            a/config.rs
            b/config.rs
            b/lib.rs
            b/main.rs
        "#]],
    );
}

#[test]
fn path_that_is_both_file_and_folder_lists_the_file_first() {
    check(
        &[("item/child", ""), ("item", "")],
        &expect![[r#"
            item
            item/child
        "#]],
    );
}
