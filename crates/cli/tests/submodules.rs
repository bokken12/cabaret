//! Submodules through `cab` as run from a shell, with a real submodule to clone.

use std::{
    fmt::Write as _,
    fs,
    path::PathBuf,
    process::{Command, Output},
};

use expect_test::expect;

/// `lib`, whose `version` file reads `v1` then `v2` at the tags so named, and `app`, whose `main`
/// has it as the submodule `lib` at `v1`. In `app`, `bump` is a change moving it to `v2`, and
/// `drop` one removing it. `app` has `main` checked out.
struct Repos {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Repos {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repos = Self { root: fs::canonicalize(dir.path()).unwrap(), _dir: dir };
        repos.git("", "init --quiet --initial-branch main lib");
        for version in ["v1", "v2"] {
            repos.release("lib", version);
        }
        repos.git("", "init --quiet --initial-branch main app");
        repos.git("app", "config user.name Alice");
        repos.git("app", "config user.email alice@example.com");
        repos.git("app", "submodule --quiet add ../lib lib");
        repos.git("app/lib", "checkout --quiet v1");
        repos.git("app", "add lib");
        repos.git("app", "commit --quiet --message root");

        repos.git("app", "switch --quiet --create bump");
        repos.git("app/lib", "checkout --quiet v2");
        repos.git("app", "commit --quiet --all --message bump");
        repos.git("app", "switch --quiet main");
        repos.git("app", "switch --quiet --create drop");
        repos.git("app", "rm --quiet --force lib");
        repos.git("app", "commit --quiet --message drop");
        repos.git("app", "switch --quiet main");
        repos.git("app", "submodule --quiet update --init");
        repos
    }

    fn run(&self, dir: &str, program: &str, args: &str) -> Output {
        Command::new(program)
            .current_dir(self.root.join(dir))
            .args(args.split_whitespace())
            // Git refuses to clone a submodule from a path otherwise.
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .envs(["AUTHOR", "COMMITTER"].map(|role| (format!("GIT_{role}_NAME"), "Alice")))
            .envs(["AUTHOR", "COMMITTER"].map(|role| (format!("GIT_{role}_EMAIL"), "alice@example.com")))
            .output()
            .unwrap()
    }

    fn git(&self, dir: &str, args: &str) -> String {
        let output = self.run(dir, "git", args);
        assert!(output.status.success(), "git {args}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Run `cab`, returning what it printed.
    fn cab(&self, dir: &str, args: &str) -> String {
        let output = self.run(dir, env!("CARGO_BIN_EXE_cab"), args);
        let printed = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        printed.replace(&self.root.display().to_string(), "<root>")
    }

    /// Commit `version` to the clone of `lib` at `dir`, tagged as itself.
    fn release(&self, dir: &str, version: &str) {
        fs::write(self.root.join(dir).join("version"), format!("{version}\n")).unwrap();
        self.git(dir, "add version");
        self.git(dir, &format!("commit --quiet --message {version}"));
        self.git(dir, &format!("tag {version}"));
    }

    /// The version of `lib` on disk in `workspace`, then what git finds uncommitted there.
    fn state(&self, workspace: &str) -> String {
        let version = fs::read_to_string(self.root.join(workspace).join("lib/version"));
        let version = version.unwrap_or_else(|_| "no lib\n".to_owned());
        version + &self.git(workspace, "status --porcelain")
    }

    /// Leave `lib` in `app` as cloning it does when interrupted: at its newest commit, with neither
    /// index nor files.
    fn interrupt_clone(&self) {
        self.git("app/lib", "checkout --quiet main");
        fs::remove_file(self.path("app/.git/modules/lib/index")).unwrap();
        fs::remove_file(self.path("app/lib/version")).unwrap();
    }

    fn path(&self, path: &str) -> PathBuf { self.root.join(path) }
}

#[test]
fn new_workspace_leaves_submodules_to_be_asked_for() {
    let repos = Repos::new();
    expect![[r#"
        <root>/app-bump
        submodules not cloned: 1; get one with `git submodule update --init <path>`
    "#]]
    .assert_eq(&repos.cab("app", "workspace add bump"));
    expect![[r#"
        no lib
    "#]]
    .assert_eq(&repos.state("app-bump"));
    repos.cab("app-bump", "change discard .");
    repos.cab("app-bump", "workspace switch drop");
    repos.cab("app-bump", "workspace switch bump");
    expect![[r#"
        no lib
    "#]]
    .assert_eq(&repos.state("app-bump"));
    repos.git("app-bump", "submodule --quiet update --init lib");
    expect![[r#"
        v2
    "#]]
    .assert_eq(&repos.state("app-bump"));
}

#[test]
fn switching_moves_submodules() {
    let repos = Repos::new();
    let mut seen = String::new();
    for change in ["bump", "main", "drop", "bump"] {
        let printed = repos.cab("app", &format!("workspace switch {change}"));
        write!(seen, "{change}: {printed}{}", repos.state("app")).unwrap();
    }
    expect![[r#"
        bump: v2
        main: v1
        drop: no lib
        bump: v2
    "#]]
    .assert_eq(&seen);
}

#[test]
fn submodule_left_behind_is_not_a_local_change() {
    let repos = Repos::new();
    repos.git("app", "switch --quiet bump");
    expect![[r#"
        v1
         M lib
    "#]]
    .assert_eq(&repos.state("app"));
    expect![[r#"
        cab: bump has nothing to commit
    "#]]
    .assert_eq(&repos.cab("app", "change commit"));
    repos.cab("app", "change discard .");
    expect![[r#"
        v2
    "#]]
    .assert_eq(&repos.state("app"));
}

#[test]
fn half_cloned_submodule_is_not_a_local_change() {
    let repos = Repos::new();
    repos.interrupt_clone();
    expect![[r#"
        cab: main has nothing to commit
    "#]]
    .assert_eq(&repos.cab("app", "change commit"));
}

#[test]
fn half_cloned_submodule_is_finished() {
    let mut seen = String::new();
    // Cut off at the very commit `bump` has, and at another than `other` has.
    for change in ["bump", "other"] {
        let repos = Repos::new();
        repos.git("app", "branch other");
        repos.git("app", "commit --quiet --allow-empty --message more");
        repos.interrupt_clone();
        let printed = repos.cab("app", &format!("workspace switch {change}"));
        write!(seen, "{change}: {printed}{}", repos.state("app")).unwrap();
    }
    expect![[r#"
        bump: v2
        other: v1
    "#]]
    .assert_eq(&seen);
}

#[test]
fn submodule_moved_ahead_is_committed() {
    let repos = Repos::new();
    repos.cab("app", "change create mine --id mine --allow short-id --parent main");
    repos.cab("app", "workspace switch mine");
    repos.git("app/lib", "checkout --quiet v2");
    expect![[r#"
        cab: workspace main has uncommitted changes; pass --allow uncommitted to override
    "#]]
    .assert_eq(&repos.cab("app", "workspace switch main"));
    expect![[r#"
        committed to mine
    "#]]
    .assert_eq(&repos.cab("app", "change commit"));
    assert_eq!(repos.git("app", "rev-parse HEAD:lib"), repos.git("lib", "rev-parse v2"));
    expect![[r#"
        v2
    "#]]
    .assert_eq(&repos.state("app"));
}

#[test]
fn added_submodule_is_committed() {
    let repos = Repos::new();
    repos.cab("app", "workspace switch drop");
    repos.git("app", "submodule --quiet add --force ../lib again");
    expect![[r#"
        committed to drop
    "#]]
    .assert_eq(&repos.cab("app", "change commit"));
    assert_eq!(repos.git("app", "rev-parse HEAD:again"), repos.git("lib", "rev-parse v2"));
    expect![[r#"
        no lib
    "#]]
    .assert_eq(&repos.state("app"));
}

#[test]
fn rebase_moves_submodule_with_its_parent() {
    let repos = Repos::new();
    repos.cab("app", "change create mine --id mine --allow short-id --parent main");
    repos.cab("app", "workspace add mine");
    repos.git("app-mine", "submodule --quiet update --init");
    fs::write(repos.path("app-mine/mine.txt"), "mine\n").unwrap();
    repos.cab("app-mine", "change commit");
    repos.git("app", "merge --quiet --ff-only bump");
    expect![[r#"
        rebased mine onto main
    "#]]
    .assert_eq(&repos.cab("app-mine", "change rebase"));
    expect![[r#"
        v2
    "#]]
    .assert_eq(&repos.state("app-mine"));
}

#[test]
fn work_in_a_submodule_is_kept() {
    let repos = Repos::new();
    fs::write(repos.path("app/lib/version"), "edited\n").unwrap();
    expect![[r#"
        cab: workspace main has uncommitted changes; pass --allow uncommitted to override
    "#]]
    .assert_eq(&repos.cab("app", "workspace switch drop"));
    expect![[""]].assert_eq(&repos.cab("app", "workspace switch drop --allow uncommitted"));
    expect![[r#"
        edited
        ?? lib/
    "#]]
    .assert_eq(&repos.state("app"));
}

#[test]
fn removing_a_workspace_guards_unpushed_submodule_commits() {
    let repos = Repos::new();
    repos.cab("app", "workspace add bump");
    repos.git("app-bump", "submodule --quiet update --init");
    repos.release("app-bump/lib", "v3");
    repos.cab("app-bump", "change commit");
    expect![[r#"
        cab: unpushed commits in lib; pass --allow unpushed-submodules to override
    "#]]
    .assert_eq(&repos.cab("app", "workspace remove bump"));
    repos.git("app-bump/lib", "push --quiet origin HEAD:refs/heads/v3");
    expect![""].assert_eq(&repos.cab("app", "workspace remove bump"));
}

#[test]
fn unreachable_submodule_is_retried() {
    let repos = Repos::new();
    repos.release("lib", "v3");
    let released = repos.git("lib", "rev-parse v3");
    repos.git("app", "switch --quiet --create ahead");
    repos.git("app", &format!("update-index --cacheinfo 160000,{},lib", released.trim()));
    repos.git("app", "commit --quiet --message ahead");
    repos.git("app", "switch --quiet main");
    fs::rename(repos.path("lib"), repos.path("away")).unwrap();
    expect![[r#"
        cab: everything else is done, but updating submodules failed; retry with `git submodule update --recursive`: fatal: '<root>/lib' does not appear to be a git repository
        fatal: Could not read from remote repository.

        Please make sure you have the correct access rights
        and the repository exists.
        fatal: '<root>/lib' does not appear to be a git repository
        fatal: Could not read from remote repository.

        Please make sure you have the correct access rights
        and the repository exists.
        fatal: Fetched in submodule path 'lib', but it did not contain <v3>. Direct fetching of that commit failed.
    "#]].assert_eq(&repos.cab("app", "workspace switch ahead").replace(released.trim(), "<v3>"));
    fs::rename(repos.path("away"), repos.path("lib")).unwrap();
    repos.cab("app", "change discard .");
    expect![[r#"
        v3
    "#]]
    .assert_eq(&repos.state("app"));
}
