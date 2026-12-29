//! Syncing: exchanging logs with origin both ways, merging writes that did not see each other,
//! and bringing the branches of origin's default branch and of open changes level either way.

use std::{collections::BTreeSet, fs, process::Command, thread};

use cabaret_lib::{
    Cabaret,
    log::{ForgeEvent, LogAction},
    safeguard::SafeguardKind,
};
use cabaret_types::WorkspaceId;
use expect_test::expect;
use nonempty_collections::NEBTreeSet;

use super::fixture::{Fixture, PLACE, alice, bob, carol, id, open_cabaret};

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

/// Seen by an instance opened before the sync too, as an editor's long-lived one is.
#[test]
fn home_says_when_this_device_last_synced() {
    let origin = Fixture::bare();
    let clone = Fixture::with_origin(&origin);
    clone.root("main", &[]);
    let earlier = open_cabaret(clone.path("main"));
    let footer = |cabaret: &Cabaret| cabaret.home_text(&bob()).unwrap().to_string().lines().last().unwrap().to_owned();
    expect!["never synced with origin"].assert_eq(&footer(&earlier));
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    expect!["synced with origin just now"].assert_eq(&footer(&earlier));
}

#[test]
fn repacks_once_due() {
    let (origin, mut clone) = synced();
    clone.append_config("[gc]\n\tautoPackLimit = 2\n[maintenance]\n\tautoDetach = false\n");
    let packs = |clone: &Fixture| {
        let files = fs::read_dir(clone.path("main/.git/objects/pack")).unwrap();
        files.filter(|file| file.as_ref().unwrap().path().extension().is_some_and(|kind| kind == "pack")).count()
    };
    let mut counts = vec![packs(&clone)];
    for n in 0..3 {
        origin.commit("main", &[("greeting.txt", &format!("hello {n}\n"))]);
        assert!(clone.cabaret.sync().unwrap().apart.is_empty());
        counts.push(packs(&clone));
    }
    expect!["[1, 2, 1, 2]"].assert_eq(&format!("{counts:?}"));
}

#[test]
fn a_missing_commit_is_looked_for_anew() {
    let (_origin, clone) = synced();
    let missing = "1111111111111111111111111111111111111111";
    fs::write(clone.path("main/.git/refs/heads/child"), missing).unwrap();
    expect![[r#"Could not peel reference to an object: object could not be found, object_id="1111111111111111111111111111111111111111", reference="refs/heads/child"; the repository opened anew lacks it too"#]].assert_eq(&format!("{:?}", clone.cabaret.snapshot(&id("child")).unwrap_err()));
}

#[test]
fn checks_out_branch_new_workspace_was_waiting_for() {
    let origin = Fixture::bare();
    origin.root("main", &[("greeting.txt", "hello\n")]);
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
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
fn pushes_local_logs() {
    let (origin, clone) = synced();
    clone.create("local", "main", &bob());
    clone.cabaret.set_title(&id("child"), Some("Retitled".into()), &BTreeSet::new()).unwrap();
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
    clone.cabaret.set_title(&id("child"), Some("Retitled".into()), &BTreeSet::new()).unwrap();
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
        format "v3"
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
    clone.cabaret.set_title(&id("child"), Some("Retitled".into()), &BTreeSet::new()).unwrap();
    clone.cabaret.sync().unwrap();
    let merged = clone.log_head("child");
    clone.cabaret.sync().unwrap();
    assert_eq!(clone.log_head("child"), merged);
    assert_eq!(origin.log_head("child"), merged);
}

#[test]
fn fast_forwards_branches_behind_origin() {
    let (origin, clone) = synced();
    origin.commit("main", &[("main.txt", "main\n")]);
    origin.commit("child", &[("child.txt", "child\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("main"), origin.tip("main"));
    assert_eq!(clone.tip("child"), origin.tip("child"));
}

/// A bare origin holding bob's `child` on `trunk`, a branch nobody has made a change of, as a
/// forge import leaves a pull request's base, and a repository on it that has synced once, as bob.
fn synced_on_trunk() -> (Fixture, Fixture) {
    let origin = Fixture::bare();
    origin.root("main", &[]);
    origin.branch("trunk", "main");
    origin.create("child", "trunk", &bob());
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    (origin, clone)
}

#[test]
fn parent_without_branch_here_is_read_from_origin() {
    let (origin, clone) = synced_on_trunk();
    expect![[r#"
        Inbox
        ◌   trunk
        ╰─○   child  add code

        Outbox
        ◌   trunk
        ╰─○   child  add code

        Workspaces
        ○   main  main

        synced with origin just now
    "#]]
    .assert_eq(&clone.cabaret.home_text(&bob()).unwrap().to_string());
    origin.commit("trunk", &[("trunk.txt", "trunk\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    clone.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    assert_eq!(clone.tip("child"), origin.tip("trunk"));
    assert_eq!(clone.branch_tip("trunk"), None);
    expect![[r#"
        child
          parents trunk
          owners bob@example.com
          title child
          base trunk
          diff (empty)
    "#]]
    .assert_eq(&clone.describe("child"));
}

#[test]
fn landing_into_parent_without_branch_here_makes_one() {
    let (origin, clone) = synced_on_trunk();
    clone.commit("child", &[("child.txt", "child\n")]);
    clone.mark_all("child");
    clone.endorse("child");
    clone.cabaret.land(&id("child"), &BTreeSet::new()).unwrap();
    assert!(clone.branch_tip("trunk").is_some());
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(origin.branch_tip("trunk"), clone.branch_tip("trunk"));
}

#[test]
fn checking_out_change_without_branch_here_makes_one() {
    let (origin, clone) = synced_on_trunk();
    clone.checkout("main");
    clone.cabaret.workspace_switch(WorkspaceId::Main.to_ref(), &id("trunk"), &BTreeSet::new()).unwrap();
    assert_eq!(clone.branch_tip("trunk"), origin.branch_tip("trunk"));
    clone.cabaret.workspace_add(&id("child"), None).unwrap();
    assert_eq!(clone.branch_tip("child"), origin.branch_tip("child"));
    expect![[r#"
        Inbox
        ◌   trunk
        ╰─○   child  add code

        Outbox
        ◌   trunk
        ╰─○   child  add code

        Workspaces
        ○   trunk    main
        ╰─○   child  main-child

        synced with origin just now
    "#]]
    .assert_eq(&clone.cabaret.home_text(&bob()).unwrap().to_string());
}

#[test]
fn branch_goes_once_origin_has_all_of_it() {
    let (origin, clone) = synced();
    assert_eq!(clone.branch_tip("child"), None);
    let ours = clone.commit("child", &[("child.txt", "child\n")]);
    // The first pushes it, and the second fetches that origin has it.
    for _ in 0..2 {
        clone.cabaret.sync().unwrap();
    }
    assert_eq!((clone.branch_tip("child"), clone.tip("child")), (None, ours));
    assert_eq!(origin.tip("child"), ours);
    // One no change was made of goes too, and one origin never had stays.
    origin.branch("plain", "main");
    clone.branch("plain", "main");
    clone.branch("ours", "main");
    clone.cabaret.sync().unwrap();
    assert_eq!(clone.branch_tip("plain"), None);
    assert!(clone.branch_tip("ours").is_some());
}

/// It may be all that is left of the branch.
#[test]
fn branch_origin_deleted_stays() {
    let (origin, clone) = synced();
    origin.branch("plain", "main");
    let left = origin.commit("plain", &[("plain.txt", "plain\n")]);
    clone.cabaret.sync().unwrap();
    clone.move_branch("plain", left);
    origin.delete_branch("plain");
    for _ in 0..2 {
        clone.cabaret.sync().unwrap();
        assert_eq!(clone.branch_tip("plain"), Some(left));
    }
}

#[test]
fn branch_a_workspace_holds_stays() {
    let (origin, clone) = synced();
    clone.checkout("child");
    clone.cabaret.sync().unwrap();
    assert_eq!(clone.branch_tip("child"), origin.branch_tip("child"));
}

/// As a rebase does, which detaches HEAD and at its end moves the branch it began on.
#[test]
fn no_branch_goes_while_git_is_partway_through_an_operation() {
    let (_origin, clone) = synced();
    clone.checkout("child");
    clone.detach("child");
    let rebase = clone.path("main").join(".git/rebase-merge");
    fs::create_dir(&rebase).unwrap();
    clone.cabaret.sync().unwrap();
    assert!(clone.branch_tip("child").is_some());
    fs::remove_dir(&rebase).unwrap();
    clone.cabaret.sync().unwrap();
    assert_eq!(clone.branch_tip("child"), None);
}

#[test]
fn follows_rewrite_another_tool_fetched_first() {
    let (origin, clone) = rewritten();
    let theirs = origin.tip("child");
    let git = |args: &[&str]| {
        let git = Command::new("git").arg("-C").arg(clone.path("main")).args(args).status().unwrap();
        assert!(git.success());
    };
    git(&["fetch", "--quiet", "origin", "+refs/heads/*:refs/remotes/origin/*"]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("child"), theirs);
    assert_eq!(origin.tip("child"), theirs);
}

/// Closing it is for someone to do, so it is not to disappear by itself.
#[test]
fn open_change_whose_branch_origin_deleted_is_still_listed() {
    let (origin, clone) = synced();
    let left = clone.tip("child");
    origin.delete_branch("child");
    clone.cabaret.sync().unwrap();
    assert!(clone.cabaret.changes().unwrap().contains(&id("child")));
    assert_eq!(clone.tip("child"), left);
}

#[test]
fn change_is_not_created_over_branch_on_origin() {
    let (_origin, clone) = synced();
    let parents = NEBTreeSet::new(id("main"));
    let error = clone.cabaret.create(&id("child"), "Mine", &parents, &bob(), &BTreeSet::new()).unwrap_err();
    expect!["child already exists on origin"].assert_eq(&format!("{error:?}"));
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

/// Each resolves one of the conflicts the rebase left, so neither's work is in the other's way.
#[test]
fn resolutions_of_one_rebase_made_twice_merge() {
    let origin = Fixture::bare();
    origin.root("main", &[("poem.txt", "red\nroses\nviolets\nblue\n")]);
    origin.create("child", "main", &alice());
    origin.commit("main", &[("poem.txt", "pink\nroses\nviolets\nindigo\n")]);
    origin.commit("child", &[("poem.txt", "white\nroses\nviolets\nmauve\n")]);
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    let resolve = |fixture: &Fixture, conflict: usize, resolution: &str| {
        let allow = BTreeSet::from([SafeguardKind::NonOwner]);
        assert!(!fixture.cabaret.rebase(&id("child"), None, &allow).unwrap().conflicts.is_empty());
        let rebased = fixture.tip("child");
        let text = fixture.text(rebased, "poem.txt").unwrap();
        let (start, _) = text.match_indices("<<<<<<< ").nth(conflict).unwrap();
        let end = start + text[start..].find(">>>>>>> main\n").unwrap() + ">>>>>>> main\n".len();
        fixture.commit("child", &[("poem.txt", &format!("{}{resolution}\n{}", &text[..start], &text[end..]))]);
        rebased
    };
    let theirs = resolve(&origin, 0, "scarlet");
    let ours = resolve(&clone, 1, "navy");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    expect![[r#"
        scarlet
        roses
        violets
        navy
    "#]]
    .assert_eq(&clone.text(clone.tip("child"), "poem.txt").unwrap());
    assert_eq!(ours, theirs);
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

/// As [`synced`], but origin has since rewritten `child`, dropping a commit the clone had synced.
fn rewritten() -> (Fixture, Fixture) {
    let (origin, clone) = synced();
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
    // However often it syncs, as an editor does in the background.
    for _ in 0..2 {
        let kept = clone.cabaret.sync().unwrap();
        expect![[r#"Synced { apart: {"child": "origin rewrote its history, and this branch has commits origin never had; fix it with git"}, squashed: {} }"#]]
        .assert_eq(&format!("{kept:?}"));
        assert_eq!(clone.tip("child"), ours);
        assert_eq!(origin.tip("child"), theirs);
    }
}

#[test]
fn follows_origin_rewritten_once_workspace_is_clean() {
    let (origin, clone) = rewritten();
    let theirs = origin.tip("child");
    clone.checkout("child");
    clone.write("greeting.txt", "typing\n");
    assert!(clone.cabaret.sync().unwrap().apart.contains_key(&id("child")));
    clone.write("greeting.txt", "hello\n");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(clone.tip("child"), theirs);
    assert_eq!(origin.tip("child"), theirs);
}

#[test]
fn reports_branches_origin_refuses_and_pushes_rest() {
    let (origin, clone) = synced();
    origin.protect("main");
    let before = origin.tip("main");
    clone.commit("main", &[("main.txt", "main\n")]);
    clone.commit("child", &[("child.txt", "child\n")]);
    clone.cabaret.set_title(&id("child"), Some("Retitled".into()), &BTreeSet::new()).unwrap();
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
    let before = origin.branch_tip("child");
    let left = clone.commit("child", &[("child.txt", "child\n")]);
    clone.archive("child");
    clone.cabaret.sync().unwrap();
    assert!(origin.snapshot("child").archived);
    assert_eq!(origin.branch_tip("child"), before);
    // The log brought the work the branch did not.
    assert_eq!(origin.tip("child"), left);
}

#[test]
fn forgets_what_origin_no_longer_has() {
    let (origin, clone) = synced();
    origin.branch("plain", "main");
    clone.cabaret.sync().unwrap();
    expect![[r#"
        refs/remotes/origin/child
        refs/remotes/origin/main
        refs/remotes/origin/plain
        refs/cabaret/remotes/origin/changes/child
    "#]]
    .assert_eq(&clone.tracked());

    origin.delete_branch("plain");
    // What was a branch is now what another is named under.
    origin.branch("plain/deeper", "main");
    clone.cabaret.sync().unwrap();
    expect![[r#"
        refs/remotes/origin/child
        refs/remotes/origin/main
        refs/remotes/origin/plain/deeper
        refs/cabaret/remotes/origin/changes/child
    "#]]
    .assert_eq(&clone.tracked());
}

#[test]
fn branch_deleted_on_origin_comes_back_only_once_committed_to() {
    let (origin, clone) = synced();
    origin.delete_branch("child");
    for _ in 0..2 {
        assert!(clone.cabaret.sync().unwrap().apart.is_empty());
        assert_eq!(origin.branch_tip("child"), None);
    }
    let revived = clone.commit("child", &[("child.txt", "child\n")]);
    clone.cabaret.sync().unwrap();
    assert_eq!(origin.branch_tip("child"), Some(revived));
}

/// Syncing leaves origin's branch of an archived change where it was, which closing its forge change
/// there would then say it was left at.
#[test]
fn archived_change_stays_so_once_its_forge_change_closes() {
    let (origin, clone) = synced();
    let tip = clone.commit("child", &[("child.txt", "child\n")]);
    clone.archive("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert_ne!(origin.branch_tip("child"), Some(tip));

    clone.cabaret.push_tip(&id("child")).unwrap();
    let head = origin.branch_tip("child").unwrap();
    assert_eq!(head, tip);
    let closed = ForgeEvent {
        id: "closed".parse().unwrap(),
        place: PLACE,
        author: alice(),
        by_app: false,
        time: 20,
        actions: vec![LogAction::Archive { tip: Some(head) }],
    };
    clone.cabaret.import_forge_events(&id("child"), &[closed]).unwrap();
    assert!(clone.snapshot("child").archived);
}

#[test]
fn pushing_tip_gives_back_branch_origin_deleted_but_never_takes_from_one_ahead() {
    let (origin, clone) = synced();
    let tip = clone.tip("child");
    origin.delete_branch("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    clone.cabaret.push_tip(&id("child")).unwrap();
    assert_eq!(origin.branch_tip("child"), Some(tip));

    clone.archive("child");
    let ahead = origin.commit("main", &[("greeting.txt", "hi\n")]);
    origin.move_branch("child", ahead);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    clone.cabaret.push_tip(&id("child")).unwrap();
    assert_eq!(origin.branch_tip("child"), Some(ahead));
}

/// As when a forge deletes the branch it merged, before bob first fetches.
#[test]
fn follow_review_reaches_whoever_first_syncs_after_the_branch_is_gone() {
    let origin = Fixture::bare();
    let obligations = "[[rule]]\nfiles = [\"**\"]\nfollow = \"bob@example.com\"\n";
    origin.root("main", &[(".cabaret/obligations.toml", obligations)]);
    origin.create("child", "main", &alice());
    origin.commit("child", &[("child.txt", "child\n")]);
    origin.mark_all("child");
    origin.endorse("child");
    origin.cabaret.land(&id("child"), &BTreeSet::new()).unwrap();
    origin.delete_branch("child");

    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    let inbox =
        |cabaret: &Cabaret| cabaret.home_text(&bob()).unwrap().to_string().split("\n\n").next().unwrap().to_owned();
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   child  1 file"#]]
    .assert_eq(&inbox(&clone.cabaret));
    clone.mark_all("child");
    expect![[r#"
        Inbox
        nothing waiting on bob@example.com"#]]
    .assert_eq(&inbox(&clone.cabaret));
}

#[test]
fn fast_forwards_clean_workspace() {
    let (origin, clone) = synced();
    clone.checkout("child");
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
    clone.checkout("child");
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
fn syncs_at_once_take_turns() {
    let (origin, clone) = synced();
    let main = clone.path("main");
    let branches: Vec<String> = (0..20).map(|n| format!("branch-{n}")).collect();
    for branch in &branches {
        origin.create(branch, "main", &alice());
    }
    for _ in 0..5 {
        for branch in &branches {
            origin.commit(branch, &[]);
        }
        thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    let synced = open_cabaret(&main).sync().unwrap();
                    assert!(synced.apart.is_empty());
                });
            }
        });
    }
}

#[test]
fn needs_origin() {
    let fixture = Fixture::new();
    expect![[r#"The remote named "origin" did not exist"#]]
        .assert_eq(&format!("{:?}", fixture.cabaret.sync().unwrap_err()));
}
