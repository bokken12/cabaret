//! `cab change` as run from a shell, for scripts to read.

use std::process::Command;

use expect_test::expect;

/// Run `command`, returning what it printed.
fn run(dir: &tempfile::TempDir, program: &str, command: &str) -> String {
    let output = Command::new(program)
        .current_dir(dir)
        .args(command.split_whitespace())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
}

#[test]
fn shows_owners_and_the_parents_set() {
    let dir = tempfile::tempdir().unwrap();
    let git = |command: &str| run(&dir, "git", command);
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    git("init --quiet --initial-branch main");
    git("config user.name Alice");
    git("config user.email alice@example.com");
    git("commit --quiet --allow-empty --message root");
    for change in ["left", "right", "child"] {
        git(&format!("branch {change}"));
    }
    cab("change parents --change left add main");
    cab("change parents --change right add main");
    cab("change owners --change child set bob@example.com alice@example.com");

    expect![[r#"
        alice@example.com
        bob@example.com
    "#]]
    .assert_eq(&cab("change owners --change child show"));
    expect![""].assert_eq(&cab("change parents --change child show"));
    expect![""].assert_eq(&cab("change parents --change child set right left"));
    expect![[r#"
        left
        right
    "#]]
    .assert_eq(&cab("change parents --change child show"));
}

#[test]
fn creates_a_change_reverting_another() {
    let dir = tempfile::tempdir().unwrap();
    let git = |command: &str| run(&dir, "git", command);
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    git("init --quiet --initial-branch main");
    git("config user.name Alice");
    git("config user.email alice@example.com");
    git("commit --quiet --allow-empty --message root");
    cab("change create Feature --id some-feature");
    git("switch --quiet some-feature");
    std::fs::write(dir.path().join("feature.txt"), "feature\n").unwrap();
    cab("change commit");

    expect![[r#"
        created some-revert with parent some-feature, reverting some-feature
    "#]]
    .assert_eq(&cab("change create --revert some-feature --id some-revert"));
    expect![[r#"
        cab: the parents hold nothing some-feature brought to revert
    "#]]
    .assert_eq(&cab("change create --revert some-feature --id misplaced-revert --parent main"));
    expect![[r#"
        error: the following required arguments were not provided:
          <TITLE>

        Usage: cab change create --parent <PARENT> <TITLE>

        For more information, try '--help'.
    "#]]
    .assert_eq(&cab("change create --parent main"));
}
