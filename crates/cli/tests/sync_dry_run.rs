//! `cab sync --dry-run` as run from a shell, for scripts to read.

use std::process::Command;

use expect_test::expect;

/// Run `program` with `args`, returning what it printed.
fn run(dir: &tempfile::TempDir, program: &str, args: &[&str]) -> String {
    let output =
        Command::new(program).current_dir(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
    String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
}

#[test]
fn lists_what_syncing_would_write() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| run(&dir, "git", args);
    let cab = |args: &[&str]| run(&dir, env!("CARGO_BIN_EXE_cab"), args);
    git(&["init", "--quiet", "--initial-branch", "main"]);
    git(&["config", "user.name", "Alice"]);
    git(&["config", "user.email", "alice@example.com"]);
    git(&["commit", "--quiet", "--allow-empty", "--message", "root"]);
    cab(&["change", "create", "Say \"hi\"", "--id", "some-feature"]);
    git(&["switch", "--quiet", "some-feature"]);
    std::fs::write(dir.path().join("feature.txt"), "feature\n").unwrap();
    cab(&["change", "commit"]);
    cab(&["change", "describe", "Two\nlines."]);
    expect![""].assert_eq(&cab(&["sync", "--dry-run"]));
    cab(&["change", "reviewing", "owners"]);
    expect![[r#"
        open for some-feature, title "Say \"hi\"", base "main", description "Two\nlines."
    "#]]
    .assert_eq(&cab(&["sync", "--dry-run"]));
    cab(&["config", "forge-export-limit", "set", "0"]);
    expect![[r#"
        open for some-feature, title "Say \"hi\"", base "main", description "Two\nlines."
        cab: exports pending: 1, over the limit of 0 a sync, so none are made; forge-export-limit sets it
    "#]]
    .assert_eq(&cab(&["sync", "--dry-run"]));
}
