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

/// `main` with `a` on it, `b` and `side` on that, and `top` on both; `main` then moves on, writing
/// what `b` does.
fn stack() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let git = |command: &str| run(&dir, "git", command);
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    let commit = |change: &str, file: &str| {
        git(&format!("switch --quiet {change}"));
        std::fs::write(dir.path().join(file), format!("{change}\n")).unwrap();
        git("add .");
        git("commit --quiet --message work");
    };
    git("init --quiet --initial-branch main");
    git("config user.name Alice");
    git("config user.email alice@example.com");
    git("commit --quiet --allow-empty --message root");
    for (change, parents) in
        [("a", "--parent main"), ("b", "--parent a"), ("side", "--parent a"), ("top", "--parent b --parent side")]
    {
        cab(&format!("change create {change} --id {change} {parents} --allow short-id"));
        commit(change, &format!("{change}.txt"));
    }
    commit("main", "b.txt");
    dir
}

#[test]
fn rebases_a_range_until_it_conflicts() {
    let dir = stack();
    let git = |command: &str| run(&dir, "git", command);
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    expect![[r#"
        rebased a onto main
        rebased b onto a
        conflicts in b.txt
        resolve them and rebase again to continue with side, top
    "#]]
    .assert_eq(&cab("change rebase main..top"));
    expect![[r#"
        a is already up to date
        cab: stopped at b
        cab: conflicts in b.txt; pass --allow conflicted to override
    "#]]
    .assert_eq(&cab("change rebase main..top"));

    git("switch --quiet b");
    std::fs::write(dir.path().join("b.txt"), "resolved\n").unwrap();
    cab("change commit");
    expect![[r#"
        a is already up to date
        b is already up to date
        rebased side onto a
        rebased top onto b, side
    "#]]
    .assert_eq(&cab("change rebase main..top"));
    expect![[r#"
        resolved
    "#]]
    .assert_eq(&git("show top:b.txt"));
}

#[test]
fn a_range_leaves_out_what_is_not_between_its_ends() {
    let dir = stack();
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    expect![[r#"
        side is already up to date
    "#]]
    .assert_eq(&cab("change rebase a..side"));
    cab("change archive --change a --allow open-children");
    expect![[r#"
        cab: stopped at side
        cab: its parents need fixing, to main; pass --allow unfixed-parents to override
    "#]]
    .assert_eq(&cab("change rebase main..side"));
    expect![[r#"
        cab: every change after main up to a is archived
    "#]]
    .assert_eq(&cab("change rebase main..a"));
}

#[test]
fn refuses_what_is_not_a_range() {
    let dir = stack();
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    let refusals = ["b..side", "a..a", "a..", "a...b", "a..b..top", "a..b --change b"]
        .map(|arguments| format!("{arguments}\n{}", cab(&format!("change rebase {arguments}"))));
    expect![[r#"
        b..side
        cab: b is not an ancestor of side

        a..a
        cab: a is not an ancestor of a

        a..
        error: invalid value 'a..' for '[PARENT|A..B]': '' is not a change: Reference name cannot be empty

        For more information, try '--help'.

        a...b
        error: invalid value 'a...b' for '[PARENT|A..B]': '.b' is not a change: Reference name cannot start with a dot

        For more information, try '--help'.

        a..b..top
        error: invalid value 'a..b..top' for '[PARENT|A..B]': 'b..top' is not a change: Reference name cannot contain repeated dots

        For more information, try '--help'.

        a..b --change b
        cab: a range names the changes to rebase; leave out --change
    "#]].assert_eq(&refusals.join("\n"));
}

/// Review and endorse each of `changes` as they now are.
fn review(dir: &tempfile::TempDir, changes: &[&str]) {
    for change in changes {
        run(dir, env!("CARGO_BIN_EXE_cab"), &format!("change mark --change {change} ."));
        run(dir, env!("CARGO_BIN_EXE_cab"), &format!("change endorse --change {change}"));
    }
}

#[test]
fn lands_a_range_gathered_into_its_lowest_change() {
    let dir = stack();
    let git = |command: &str| run(&dir, "git", command);
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    // Only what the test repository's one owner cannot help, so that review has to be carried.
    let land = "change land main..top --allow few-owners";
    expect![[r#"
        cab: stopped at side
        cab: files left to review by: alice@example.com; pass --allow unreviewed to override
        cab: owners not yet endorsed: alice@example.com; pass --allow unendorsed to override
        cab: it has fewer owners (1) than the 2 it is to have; pass --allow few-owners to override
        cab: files of “a” left to review by: alice@example.com; pass --allow parent-unreviewed to override
    "#]]
    .assert_eq(&cab("change land main..top"));
    cab("change rebase a..top");
    review(&dir, &["a", "b", "side", "top"]);
    expect![[r#"
        landed side into a
        landed b into a
        landed top into a
        cab: stopped at a
        cab: a would land conflicts in main, a root; rebase and resolve first
    "#]]
    .assert_eq(&cab(land));

    cab("change rebase --change a");
    git("switch --quiet a");
    std::fs::write(dir.path().join("b.txt"), "resolved\n").unwrap();
    cab("change commit");
    review(&dir, &["a"]);
    expect![[r#"
        landed a into main
    "#]]
    .assert_eq(&cab(land));
    expect![[r#"
        a
        work
        root
    "#]]
    .assert_eq(&git("log --first-parent --format=%s main"));
    expect![[r#"
        a
        rebase: merge main into a
        top
        b
        side
        create: merge side into top
    "#]]
    .assert_eq(&git("log --merges --format=%s main"));
    expect![[r#"
        cab: every change after main up to top is archived
    "#]]
    .assert_eq(&cab(land));
}

#[test]
fn lands_a_range_through_a_permanent_change() {
    let dir = stack();
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    cab("change make-permanent --change a");
    review(&dir, &["a", "side"]);
    expect![[r#"
        landed side into a
        landed a into main
    "#]]
    .assert_eq(&cab("change land main..side --allow few-owners"));
}

#[test]
fn a_change_on_a_parent_outside_the_range_stops_it() {
    let dir = stack();
    let cab = |command: &str| run(&dir, env!("CARGO_BIN_EXE_cab"), command);
    expect![[r#"
        cab: stopped at top
        cab: top cannot land while it has multiple parents
    "#]]
    .assert_eq(&cab("change land b..top"));
    expect![[r#"
        error: invalid value 'side' for '[A..B]': a range is two changes with '..' between

        For more information, try '--help'.
    "#]]
    .assert_eq(&cab("change land side"));
    expect![[r#"
        error: the argument '[A..B]' cannot be used with '--dry-run'

        Usage: cab change land <A..B>

        For more information, try '--help'.
    "#]]
    .assert_eq(&cab("change land main..side --dry-run"));
}
