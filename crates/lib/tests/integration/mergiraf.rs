//! Merging with mergiraf, which these tests need installed, at whatever version.

use std::{collections::BTreeSet, process::Command};

use cabaret_lib::Rebase;
use expect_test::expect;

use super::fixture::{Fixture, alice, id};

const CONFIG_FILE: &str = ".cabaret/config.toml";
const BASE: &str = "use a::A;\nuse z::Z;\n";
const OURS: &str = "use a::A;\nuse b::B;\nuse z::Z;\n";
const THEIRS: &str = "use a::A;\nuse c::C;\nuse z::Z;\n";

fn config(version: &str) -> String { format!("merge-driver = {{ mergiraf = \"{version}\" }}\n") }

fn installed() -> String {
    let output = Command::new("mergiraf").arg("--version").output().expect("mergiraf is installed");
    let version = String::from_utf8(output.stdout).unwrap();
    config(version.trim().strip_prefix("mergiraf ").unwrap())
}

/// `child` and then `main` having added an import in the same place, with `config` in both.
fn imports(config: &str) -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[(CONFIG_FILE, config), ("lib.rs", BASE)]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("lib.rs", OURS)]);
    fixture.commit("main", &[("lib.rs", THEIRS)]);
    fixture
}

fn rebase(fixture: &Fixture) -> Rebase { fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap() }

fn lib(fixture: &Fixture) -> String { fixture.text(fixture.tip("child"), "lib.rs").unwrap() }

#[test]
fn merges_by_syntax_where_lines_conflict() {
    let text = imports("");
    expect![[r#"Rebase { merged: {"main"}, conflicts: {"lib.rs"}, remaining: {} }"#]]
        .assert_eq(&format!("{:?}", rebase(&text)));

    let fixture = imports(&installed());
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&format!("{:?}", rebase(&fixture)));
    expect![[r#"
        use a::A;
        use b::B;
        use c::C;
        use z::Z;
    "#]]
    .assert_eq(&lib(&fixture));
}

#[test]
fn conflicts_are_marked_as_text_ones_are() {
    let fixture = imports(&installed());
    fixture.commit("child", &[("lib.rs", "fn f() -> u8 { 1 }\n")]);
    fixture.commit("main", &[("lib.rs", "fn f() -> u8 { 2 }\n")]);
    expect![[r#"Rebase { merged: {"main"}, conflicts: {"lib.rs"}, remaining: {} }"#]]
        .assert_eq(&format!("{:?}", rebase(&fixture)));
    expect![[r#"
        <<<<<<< child
        fn f() -> u8 { 1 }
        ||||||| base
        =======
        fn f() -> u8 { 2 }
        >>>>>>> main
    "#]]
    .assert_eq(&lib(&fixture));
}

/// Mergiraf hands a file already holding markers to `git merge-file`, which leaves out the base.
#[test]
fn conflicts_on_conflicts_lack_their_base() {
    let fixture = imports(&installed());
    fixture.commit("child", &[("lib.rs", "<<<<<<< a\n1\n||||||| b\n2\n=======\n3\n>>>>>>> c\nours\n")]);
    fixture.cabaret.rebase(&id("child"), None, &["conflicted".parse().unwrap()].into()).unwrap();
    expect![[r#"
        <<<<<<< child
        <<<<<<< a
        1
        ||||||| b
        2
        =======
        3
        >>>>>>> c
        ours
        =======
        use a::A;
        use c::C;
        use z::Z;
        >>>>>>> main
    "#]]
    .assert_eq(&lib(&fixture));
}

#[test]
fn review_of_a_clean_rebase_has_nothing_left() {
    let fixture = imports(&installed());
    fixture.mark_all("child");
    rebase(&fixture);
    expect!["[]"].assert_eq(&format!("{:?}", fixture.cabaret.review_files(&id("child"), &[]).unwrap()));
}

#[test]
fn parent_config_applies_as_it_is_merged_in() {
    let fixture = imports("");
    fixture.commit("main", &[(CONFIG_FILE, &installed())]);
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&format!("{:?}", rebase(&fixture)));
}

#[test]
fn local_changes_merge_by_syntax() {
    let fixture = Fixture::new();
    fixture.root("main", &[(CONFIG_FILE, &installed()), ("lib.rs", BASE)]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.commit("main", &[("lib.rs", THEIRS)]);
    fixture.checkout("child");
    fixture.write("lib.rs", OURS);
    rebase(&fixture);
    let worktree = fixture.worktree();
    expect![[r#"lib.rs "use a::A;\nuse b::B;\nuse c::C;\nuse z::Z;\n""#]]
        .assert_eq(worktree.lines().find(|line| line.starts_with("lib.rs")).unwrap());
}

#[test]
fn other_version_is_refused_only_when_needed() {
    let fixture = imports(&config("0.0.1"));
    let error = fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap_err();
    let error = format!("{error:?}");
    let (before, after) = error.split_once(", but found mergiraf ").unwrap();
    expect!["this repository merges with mergiraf 0.0.1"].assert_eq(before);
    expect!["install it with `cargo install --locked mergiraf@0.0.1`"].assert_eq(after.split_once("; ").unwrap().1);

    fixture.commit("child", &[("lib.rs", BASE)]);
    expect![[r#"Rebase { merged: {"main"}, conflicts: {}, remaining: {} }"#]]
        .assert_eq(&format!("{:?}", rebase(&fixture)));
}
