//! Syncing: exchanging logs with origin both ways, merging writes that did not see each other,
//! and bringing the default branch and the local branches of open changes level with origin's
//! either way. A change neither written to nor checked out here has no local branch, and is read
//! at origin's.

use std::collections::BTreeSet;

use cabaret_lib::{Cabaret, WorkspaceId, safeguard::SafeguardKind};
use expect_test::expect;
use nonempty_collections::nebts;

use super::fixture::{Fixture, alice, bob, carol, id, open_cabaret};

/// A bare origin holding `child` on `main`, and a repository on it that has synced once, as bob,
/// and checked out `main`.
fn synced() -> (Fixture, Fixture) {
    let origin = Fixture::bare();
    origin.root("main", &[("greeting.txt", "hello\n")]);
    origin.create("child", "main", &alice());
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    clone.checkout("main");
    (origin, clone)
}

/// Check `change` out in the main workspace.
fn switch(fixture: &Fixture, change: &str) {
    fixture.cabaret.workspace_switch(WorkspaceId::Main.to_ref(), &id(change), &BTreeSet::new()).unwrap();
}

/// Seen by an instance opened before the sync too, as an editor's long-lived one is.
#[test]
fn home_says_when_this_device_last_synced() {
    let origin = Fixture::bare();
    let clone = Fixture::with_origin(&origin);
    clone.root("main", &[]);
    let earlier = open_cabaret(clone.path("main"));
    let footer = |cabaret: &Cabaret| cabaret.home_page(&bob()).unwrap().to_string().lines().last().unwrap().to_owned();
    expect!["never synced with origin"].assert_eq(&footer(&earlier));
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    expect!["synced with origin just now"].assert_eq(&footer(&earlier));
}

#[test]
fn checks_out_branch_new_workspace_was_waiting_for() {
    let (_origin, clone) = synced();
    expect![[r#"
        clean
        greeting.txt "hello\n"
    "#]]
    .assert_eq(&clone.worktree());
}

#[test]
fn leaves_branch_whose_files_are_in_way_of_checkout() {
    let origin = Fixture::bare();
    origin.root("main", &[("greeting.txt", "hello\n")]);
    let clone = Fixture::with_origin(&origin);
    clone.write("greeting.txt", "mine\n");
    expect![[r#"
        {
            "main": "greeting.txt is in the way in workspace main",
        }
    "#]]
    .assert_debug_eq(&clone.cabaret.sync().unwrap().apart);
    assert!(!clone.cabaret.changes().unwrap().contains(&id("main")));
    expect![[r#"
        clean
        greeting.txt "mine\n"
    "#]]
    .assert_eq(&clone.worktree());
}

#[test]
fn takes_origin_logs_and_branches() {
    let (origin, clone) = synced();
    assert_eq!(clone.log_head("child"), origin.log_head("child"));
    expect![[r#"
        child
          parents main
          owners alice@example.com
          title child
          base main
          diff (empty)
    "#]]
    .assert_eq(&clone.describe("child"));
}

#[test]
fn reads_change_with_no_local_branch_at_origin() {
    let (origin, clone) = synced();
    origin.commit("child", &[("child.txt", "child\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("child"), origin.tip("child"));
    assert!(!clone.has_branch("child"));
    expect![[r#"
        child
          parents main
          owners alice@example.com
          title child
          base main
          diff +child.txt
    "#]]
    .assert_eq(&clone.describe("child"));
}

/// A plain branch of origin's, with no log, is no change here.
#[test]
fn lists_logged_changes_with_no_local_branch() {
    let (origin, clone) = synced();
    origin.branch("plain", "main");
    clone.cabaret.sync().unwrap();
    expect![[r#"{"child", "main"}"#]].assert_eq(&format!("{:?}", clone.cabaret.changes().unwrap()));
    expect![[r#"
        Inbox
        ○   child  add code

        Outbox
        ○   child  add code

        Workspaces
        ○   main  main

        synced with origin just now
    "#]]
    .assert_eq(&clone.cabaret.home_page(&alice()).unwrap().to_string());
}

#[test]
fn log_only_write_makes_no_branch() {
    let (origin, clone) = synced();
    clone.cabaret.set_title(&id("child"), Some("Retitled".into())).unwrap();
    clone.cabaret.add_owner(&id("child"), &bob()).unwrap();
    clone.cabaret.sync().unwrap();
    assert!(!clone.has_branch("child"));
    assert_eq!(origin.log_head("child"), clone.log_head("child"));
}

#[test]
fn rebase_makes_branch_and_sync_pushes_it() {
    let (origin, clone) = synced();
    origin.commit("main", &[("main.txt", "main\n")]);
    clone.cabaret.sync().unwrap();
    let allow = BTreeSet::from([SafeguardKind::NonOwner]);
    clone.cabaret.rebase(&id("child"), None, &allow).unwrap();
    assert!(clone.has_branch("child"));
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.tip("child"), clone.tip("child"));
    assert_eq!(origin.tip("child"), origin.tip("main"));
}

/// A rebase that finds nothing to merge moves no tip.
#[test]
fn rebase_onto_parent_already_merged_makes_no_branch() {
    let (_origin, clone) = synced();
    let allow = BTreeSet::from([SafeguardKind::NonOwner]);
    clone.cabaret.rebase(&id("child"), None, &allow).unwrap();
    assert!(!clone.has_branch("child"));
}

#[test]
fn land_makes_branch_of_parent_and_dry_run_does_not() {
    let (origin, clone) = synced();
    clone.create("grandchild", "child", &bob());
    clone.commit("grandchild", &[("grandchild.txt", "grandchild\n")]);
    let allow = BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::Unendorsed, SafeguardKind::FewOwners]);
    clone.cabaret.land_dry_run(&id("grandchild"), &allow).unwrap();
    assert!(!clone.has_branch("child"));
    clone.cabaret.land(&id("grandchild"), &allow).unwrap();
    assert!(clone.has_branch("child"));
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.tip("child"), clone.tip("child"));
}

#[test]
fn switching_workspace_makes_branch_at_origin() {
    let (origin, clone) = synced();
    switch(&clone, "child");
    assert!(clone.has_branch("child"));
    assert_eq!(clone.tip("child"), origin.tip("child"));
}

#[test]
fn adding_workspace_makes_branch_at_origin() {
    let (origin, clone) = synced();
    clone.add_workspace("child");
    assert!(clone.has_branch("child"));
    assert_eq!(clone.tip("child"), origin.tip("child"));
}

#[test]
fn syncs_own_branches_and_leaves_others_unmade() {
    let (origin, clone) = synced();
    clone.create("mine", "main", &bob());
    clone.commit("mine", &[("mine.txt", "mine\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.tip("mine"), clone.tip("mine"));
    origin.commit("mine", &[("theirs.txt", "theirs\n")]);
    origin.commit("child", &[("child.txt", "child\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert!(clone.has_branch("mine"));
    assert_eq!(clone.tip("mine"), origin.tip("mine"));
    assert!(!clone.has_branch("child"));
}

/// The name is taken, though by no branch here.
#[test]
fn creating_change_named_as_one_on_origin_is_an_error() {
    let (_origin, clone) = synced();
    let error = clone.cabaret.create("child", &nebts![id("main")], &bob(), &BTreeSet::new());
    expect!["child already exists"].assert_eq(&format!("{:?}", error.unwrap_err()));
}

/// A change read at origin's branch is none once origin has no such branch.
#[test]
fn forgets_branch_origin_deleted() {
    let (origin, clone) = synced();
    origin.branch("plain", "main");
    clone.cabaret.sync().unwrap();
    let tip = clone.tip("child");
    origin.delete_branch("child");
    origin.delete_branch("plain");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    expect!["no change is named child"].assert_eq(&format!("{:?}", clone.cabaret.snapshot(&id("child")).unwrap_err()));
    expect!["no change is named plain"].assert_eq(&format!("{:?}", clone.cabaret.snapshot(&id("plain")).unwrap_err()));
    expect![[r#"{"child"}"#]].assert_eq(&format!("{:?}", clone.cabaret.orphans().unwrap()));

    origin.move_branch("child", tip);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("child"), tip);
}

/// Whoever holds the branch of an open change keeps the change: nothing tells a branch origin
/// deleted from one never pushed.
#[test]
fn pushes_back_branch_origin_deleted_from_under_local_one() {
    let (origin, clone) = synced();
    clone.track("child");
    let tip = clone.tip("child");
    origin.delete_branch("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.branch_tip("child"), Some(tip));
    assert_eq!(clone.tip("child"), tip);
}

/// As a forge leaves a merged or closed head: archived, so not a branch to bring level.
#[test]
fn leaves_deleted_branch_of_archived_change_deleted() {
    let (origin, clone) = synced();
    clone.track("child");
    let tip = clone.tip("child");
    origin.archive("child");
    origin.delete_branch("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.branch_tip("child"), None);
    assert!(clone.snapshot("child").archived);
    assert_eq!(clone.tip("child"), tip);
}

#[test]
fn pushes_local_logs() {
    let (origin, clone) = synced();
    clone.create("local", "main", &bob());
    clone.cabaret.set_title(&id("child"), Some("Retitled".into())).unwrap();
    clone.cabaret.sync().unwrap();
    assert_eq!(origin.log_head("local"), clone.log_head("local"));
    assert_eq!(origin.log_head("child"), clone.log_head("child"));
    expect![[r#"
        child
          parents main
          owners alice@example.com
          title Retitled
          base main
          diff (empty)
    "#]]
    .assert_eq(&origin.describe("child"));
}

#[test]
fn writes_that_did_not_see_each_other_merge() {
    let (origin, clone) = synced();
    origin.cabaret.add_owner(&id("child"), &carol()).unwrap();
    origin.cabaret.set_description(&id("child"), Some("Described at origin.".into())).unwrap();
    clone.cabaret.set_title(&id("child"), Some("Retitled".into())).unwrap();
    clone.cabaret.sync().unwrap();
    assert_eq!(origin.log_head("child"), clone.log_head("child"));
    expect![[r#"
        child
          parents main
          owners alice@example.com carol@example.com
          title Retitled
          description Described at origin.
          base main
          diff (empty)
    "#]]
    .assert_eq(&origin.describe("child"));
    expect![[r#"
        message "merge\n"
        actions.jsonl ""
        description.md "Described at origin."
        format "v2"
    "#]]
    .assert_eq(&clone.metadata("child"));
}

#[test]
fn conflicting_descriptions_keep_both() {
    let (origin, clone) = synced();
    origin.cabaret.set_description(&id("child"), Some("Described at origin.\n".into())).unwrap();
    clone.cabaret.set_description(&id("child"), Some("Described by bob.\n".into())).unwrap();
    clone.cabaret.sync().unwrap();
    expect![[r#"
        <<<<<<< bob@example.com
        Described by bob.
        ||||||| base
        =======
        Described at origin.
        >>>>>>> alice@example.com
    "#]]
    .assert_eq(&clone.snapshot("child").description.unwrap());
}

#[test]
fn syncing_again_changes_nothing() {
    let (origin, clone) = synced();
    origin.cabaret.add_owner(&id("child"), &carol()).unwrap();
    clone.cabaret.set_title(&id("child"), Some("Retitled".into())).unwrap();
    clone.cabaret.sync().unwrap();
    let merged = clone.log_head("child");
    clone.cabaret.sync().unwrap();
    assert_eq!(clone.log_head("child"), merged);
    assert_eq!(origin.log_head("child"), merged);
}

#[test]
fn fast_forwards_branches_behind_origin() {
    let (origin, clone) = synced();
    clone.track("child");
    origin.commit("main", &[("main.txt", "main\n")]);
    origin.commit("child", &[("child.txt", "child\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("main"), origin.tip("main"));
    assert_eq!(clone.tip("child"), origin.tip("child"));
}

#[test]
fn pushes_branches_ahead_of_origin() {
    let (origin, clone) = synced();
    clone.commit("main", &[("main.txt", "main\n")]);
    clone.commit("child", &[("child.txt", "child\n")]);
    clone.create("local", "main", &bob());
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.tip("main"), clone.tip("main"));
    assert_eq!(origin.tip("child"), clone.tip("child"));
    assert_eq!(origin.tip("local"), clone.tip("local"));
}

#[test]
fn merges_branches_both_committed_to() {
    let (origin, clone) = synced();
    let theirs = origin.commit("child", &[("alice.txt", "alice\n")]);
    let ours = clone.commit("child", &[("bob.txt", "bob\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    let merged = clone.tip("child");
    assert_eq!(clone.parents(merged), [ours, theirs]);
    assert_eq!(origin.tip("child"), merged);
    expect!["sync: merge origin/child into child"].assert_eq(&clone.message(merged));
    expect![[r#"
        child
          parents main
          owners alice@example.com
          title child
          base main
          diff +alice.txt +bob.txt
    "#]]
    .assert_eq(&clone.describe("child"));
}

#[test]
fn merges_conflicting_branches_with_markers() {
    let (origin, clone) = synced();
    origin.commit("child", &[("child.txt", "alice\n")]);
    clone.commit("child", &[("child.txt", "bob\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.tip("child"), clone.tip("child"));
    expect![[r#"
        <<<<<<< child
        bob
        ||||||| base
        =======
        alice
        >>>>>>> origin/child
    "#]]
    .assert_eq(&clone.text(clone.tip("child"), "child.txt").unwrap());
}

#[test]
fn merges_into_clean_workspace() {
    let (origin, clone) = synced();
    origin.commit("child", &[("alice.txt", "alice\n")]);
    clone.commit("child", &[("bob.txt", "bob\n")]);
    clone.checkout("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    expect![[r#"
        clean
        alice.txt "alice\n"
        bob.txt "bob\n"
        greeting.txt "hello\n"
    "#]]
    .assert_eq(&clone.worktree());
}

/// As [`synced`], but the clone has a local branch for `child`, and origin has since rewritten
/// it, dropping a commit the clone had synced.
fn rewritten() -> (Fixture, Fixture) {
    let (origin, clone) = synced();
    clone.track("child");
    origin.commit("child", &[("dropped.txt", "dropped\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    origin.branch("child", "main");
    origin.commit("child", &[("child.txt", "child\n")]);
    (origin, clone)
}

#[test]
fn follows_origin_rewritten_over_pushed_branch() {
    let (origin, clone) = rewritten();
    clone.checkout("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("child"), origin.tip("child"));
    expect![[r#"
        clean
        child.txt "child\n"
        greeting.txt "hello\n"
    "#]]
    .assert_eq(&clone.worktree());
}

#[test]
fn leaves_branches_origin_rewrote_under_unpushed_commits() {
    let (origin, clone) = rewritten();
    let ours = clone.commit("child", &[("local.txt", "local\n")]);
    let theirs = origin.tip("child");
    let kept = clone.cabaret.sync().unwrap();
    expect![[r#"Synced { apart: {"child": "origin rewrote its history, and this branch has commits origin never had; fix it with git"}, squashed: {} }"#]]
    .assert_eq(&format!("{kept:?}"));
    assert_eq!(clone.tip("child"), ours);
    assert_eq!(origin.tip("child"), theirs);
}

#[test]
fn reports_branches_origin_refuses_and_pushes_rest() {
    let (origin, clone) = synced();
    origin.protect("main");
    let before = origin.tip("main");
    clone.commit("main", &[("main.txt", "main\n")]);
    clone.commit("child", &[("child.txt", "child\n")]);
    clone.cabaret.set_title(&id("child"), Some("Retitled".into())).unwrap();
    let kept = clone.cabaret.sync().unwrap();
    expect![[r#"Synced { apart: {"main": "origin refused it: [remote rejected] (hook declined)"}, squashed: {} }"#]]
        .assert_eq(&format!("{kept:?}"));
    assert_eq!(origin.tip("main"), before);
    assert_eq!(origin.tip("child"), clone.tip("child"));
    assert_eq!(origin.log_head("child"), clone.log_head("child"));
}

#[test]
fn leaves_plain_branches() {
    let (origin, clone) = synced();
    origin.branch("theirs", "main");
    clone.branch("ours", "main");
    clone.cabaret.sync().unwrap();
    assert!(!clone.cabaret.changes().unwrap().contains(&id("theirs")));
    assert!(!origin.cabaret.changes().unwrap().contains(&id("ours")));
}

#[test]
fn leaves_archived_branches() {
    let (origin, clone) = synced();
    let before = origin.tip("child");
    let archived = clone.commit("child", &[("child.txt", "child\n")]);
    clone.archive("child");
    clone.cabaret.sync().unwrap();
    assert!(origin.snapshot("child").archived);
    assert_eq!(origin.branch_tip("child"), Some(before));
    // The log brings the tip its archive recorded.
    assert_eq!(origin.tip("child"), archived);
}

#[test]
fn clone_reads_archived_change_whose_branch_is_gone() {
    let origin = Fixture::bare();
    origin.root("main", &[("greeting.txt", "hello\n")]);
    origin.create("child", "main", &alice());
    let tip = origin.commit("child", &[("child.txt", "child\n")]);
    origin.archive("child");
    origin.delete_branch("child");
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert!(!clone.has_branch("child"));
    assert_eq!(clone.tip("child"), tip);
    assert_eq!(clone.text(tip, "child.txt").as_deref(), Some("child\n"));
    let files = clone.cabaret.changed_files(&id("child"), &[]).unwrap();
    expect![[r#"["child.txt"]"#]]
        .assert_eq(&format!("{:?}", files.iter().map(|file| file.path().to_string()).collect::<Vec<_>>()));
}

#[test]
fn unarchiving_change_whose_branch_is_gone_pushes_it_back() {
    let origin = Fixture::bare();
    origin.root("main", &[("greeting.txt", "hello\n")]);
    origin.create("child", "main", &alice());
    let tip = origin.commit("child", &[("child.txt", "child\n")]);
    origin.archive("child");
    origin.delete_branch("child");
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    clone.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap();
    assert_eq!(clone.branch_tip("child"), Some(tip));
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.branch_tip("child"), Some(tip));
    assert!(!origin.snapshot("child").archived);
}

/// A workspace holds the local branch, which an archive made elsewhere leaves where it was.
#[test]
fn workspace_of_change_archived_elsewhere_switches_from_its_branch() {
    let (origin, clone) = synced();
    switch(&clone, "child");
    clone.write("child.txt", "one\n");
    clone.cabaret.commit(&id("child"), &[], &BTreeSet::new()).unwrap();
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    let archived = origin.commit("child", &[("child.txt", "two\n")]);
    origin.archive("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("child"), archived);
    assert_ne!(clone.branch_tip("child"), Some(archived));
    switch(&clone, "main");
    expect![[r#"
        clean
        greeting.txt "hello\n"
    "#]]
    .assert_eq(&clone.worktree());
}

#[test]
fn fast_forwards_clean_workspace() {
    let (origin, clone) = synced();
    switch(&clone, "child");
    origin.commit("child", &[("child.txt", "child\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("child"), origin.tip("child"));
    expect![[r#"
        clean
        child.txt "child\n"
        greeting.txt "hello\n"
    "#]]
    .assert_eq(&clone.worktree());
}

#[test]
fn leaves_workspace_with_uncommitted_changes_behind_origin() {
    let (origin, clone) = synced();
    switch(&clone, "child");
    clone.write("greeting.txt", "hello, bob\n");
    let before = clone.tip("child");
    origin.commit("child", &[("child.txt", "child\n")]);
    let kept = clone.cabaret.sync().unwrap();
    expect![[r#"Synced { apart: {"child": "behind origin: workspace main has uncommitted changes"}, squashed: {} }"#]]
        .assert_eq(&format!("{kept:?}"));
    assert_eq!(clone.tip("child"), before);
    expect![[r#"
        dirty
        greeting.txt "hello, bob\n"
    "#]]
    .assert_eq(&clone.worktree());
}

#[test]
fn pushes_from_workspace_with_uncommitted_changes() {
    let (origin, clone) = synced();
    let ours = clone.commit("child", &[("child.txt", "child\n")]);
    clone.checkout("child");
    clone.write("greeting.txt", "hello, bob\n");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.tip("child"), ours);
}

#[test]
fn needs_origin() {
    let fixture = Fixture::new();
    expect![[r#"The remote named "origin" did not exist"#]]
        .assert_eq(&format!("{:?}", fixture.cabaret.sync().unwrap_err()));
}
