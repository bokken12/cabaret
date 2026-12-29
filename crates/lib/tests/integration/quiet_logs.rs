//! The logs of quiet changes moving into origin's archive, and what devices that did not see it
//! happen do to it.

use std::{collections::BTreeSet, fmt::Write, thread};

use cabaret_lib::{
    Actor, ForgeChangeId, Identity,
    log::{EventPlace, ForgeEvent, LogAction},
};
use expect_test::expect;

use super::fixture::{Fixture, alice, choices, id};

/// `child` on `main` at origin, reviewed and endorsed, where changes are quiet once archived, and
/// `N` repositories of alice's synced with it.
fn shared<const N: usize>(config: &str) -> (Fixture, [Fixture; N]) {
    let origin = Fixture::bare();
    origin.root("main", &[(".cabaret/config.toml", config)]);
    origin.create("child", "main", &alice());
    origin.commit("child", &[("child.txt", "child\n")]);
    origin.mark_all("child");
    origin.endorse("child");
    let clones = [(); N].map(|()| {
        let mut clone = Fixture::with_origin(&origin);
        clone.cabaret = clone.cabaret.acting_as(Actor::Authenticated(alice()));
        sync(&clone);
        clone
    });
    (origin, clones)
}

const AT_ONCE: &str = "delete-archived-after-days = 0\n";

const AFTER_A_MONTH: &str = "delete-archived-after-days = 30\n";

fn sync(clone: &Fixture) {
    let apart = clone.cabaret.sync().unwrap().apart;
    assert!(apart.is_empty(), "{apart:?}");
}

fn land(fixture: &Fixture, change: &str) { fixture.cabaret.land(&id(change), &BTreeSet::new()).unwrap(); }

/// Write to `child`'s log that it was archived in 1970.
fn archive_long_ago(clone: &Fixture) {
    let tip = clone.tip("child");
    let archive = [LogAction::Archive { tip: Some(tip) }];
    clone.move_log("child", clone.log_commit(&[clone.log_head("child"), tip], 1000, &archive));
}

fn owner(name: &str) -> Identity { Identity(format!("{name}@example.com")) }

#[test]
fn quiet_change_keeps_no_ref_of_its_own() {
    let (origin, [lander, other]) = shared(AT_ONCE);
    land(&lander, "child");
    let page = lander.show("child");
    // What was last fetched of a branch still here goes only the sync after the branch does.
    for clone in [&lander, &other, &lander, &other] {
        sync(clone);
    }
    expect![[r#"
        refs/heads/main
        refs/cabaret/archive
        refs/cabaret/changes/main
    "#]]
    .assert_eq(&origin.refs());
    expect![[r#"
        refs/heads/main
        refs/remotes/origin/main
        refs/cabaret/changes/main
        refs/cabaret/remotes/origin/archive
        refs/cabaret/remotes/origin/changes/main
    "#]]
    .assert_eq(&lander.refs());
    assert_eq!(other.refs(), lander.refs());
    for clone in [&lander, &other] {
        assert_eq!(clone.show("child"), page);
    }
}

#[test]
fn archive_takes_in_logs_time_after_time() {
    let (origin, [lander, other]) = shared(AT_ONCE);
    origin.create("later", "main", &alice());
    land(&lander, "child");
    sync(&lander);
    sync(&lander);
    origin.archive("later");
    sync(&lander);
    sync(&other);
    for change in ["child", "later"] {
        assert!(!origin.has_log(change) && other.snapshot(change).archived, "{change}");
    }
}

#[test]
fn archive_in_format_unknown_here_is_refused() {
    let (origin, [clone]) = shared(AT_ONCE);
    let refusal = |format| {
        origin.move_archive(origin.formatted_commit(format, &[], 0));
        format!("{:?}", clone.cabaret.sync().unwrap_err())
    };
    expect![[r#"
        origin's archive is in format v2, which takes a newer Cabaret than this one to read
        origin's archive has no format
    "#]]
    .assert_eq(&format!("{}\n{}\n", refusal(Some("v2")), refusal(None)));
}

#[test]
fn log_stays_until_its_change_is_quiet() {
    let (origin, [clone]) = shared(AFTER_A_MONTH);
    land(&clone, "child");
    sync(&clone);
    assert!(origin.has_log("child") && clone.has_log("child"));
}

/// Each `child` was archived long ago with its own config, on a trunk that would have it deleted.
#[test]
fn change_is_deleted_as_its_own_config_says() {
    let mut kept = String::new();
    for config in ["", "delete-archived-after-days = \"never\"", "delete-archived-after-days = 30", "unknown = 1"] {
        let (origin, [clone]) = shared(AT_ONCE);
        clone.commit("child", &[(".cabaret/config.toml", config)]);
        sync(&clone);
        archive_long_ago(&clone);
        sync(&clone);
        let (log, branch) = (origin.has_log("child"), origin.branch_tip("child").is_some());
        writeln!(kept, "{config:?}: log {log}, branch {branch}").unwrap();
    }
    expect![[r#"
        "": log true, branch true
        "delete-archived-after-days = \"never\"": log true, branch true
        "delete-archived-after-days = 30": log false, branch false
        "unknown = 1": log true, branch true
    "#]]
    .assert_eq(&kept);
}

#[test]
fn log_stays_while_an_open_change_is_on_its_change() {
    let (origin, [lander, other]) = shared(AT_ONCE);
    land(&lander, "child");
    // Yet to hear of the land, which would have put it on `main`.
    other.create("grandchild", "child", &alice());
    sync(&other);
    sync(&lander);
    assert!(origin.has_log("child"));
    lander.cabaret.fix_parents(&id("grandchild"), &BTreeSet::new()).unwrap();
    sync(&lander);
    assert!(!origin.has_log("child"));
}

#[test]
fn branch_a_workspace_holds_stays_here() {
    let (origin, [clone]) = shared(AT_ONCE);
    clone.add_workspace("child");
    land(&clone, "child");
    sync(&clone);
    assert_eq!(origin.branch_tip("child"), None);
    assert!(clone.branch_tip("child").is_some());
}

#[test]
fn branch_origin_protects_does_not_keep_the_log() {
    let (origin, [clone]) = shared(AT_ONCE);
    land(&clone, "child");
    origin.refuse_deleting("refs/heads/child");
    sync(&clone);
    assert!(!origin.has_log("child"));
    assert!(origin.branch_tip("child").is_some());
}

/// `behind` marks a landed change it last saw as open, then hears that its log was archived.
#[test]
fn write_that_did_not_see_the_move_gives_the_log_its_ref_back() {
    let (origin, [lander, behind]) = shared(AT_ONCE);
    land(&lander, "child");
    behind.cabaret.add_owner(&id("child"), &owner("late")).unwrap();
    sync(&lander);
    assert!(!origin.has_log("child"));

    // Synced again and again, the log goes back once the write is on it.
    let tip = lander.tip("child");
    sync(&behind);
    sync(&lander);
    for clone in [&lander, &behind] {
        let child = clone.snapshot("child");
        assert!(child.archived && child.owners.contains(&owner("late")));
        assert_eq!(child.tip, tip);
    }
}

/// A push cannot be told of a move made since the fetch it followed, so gives back a ref to a log
/// the archive holds.
#[test]
fn log_pushed_back_unchanged_is_deleted_again() {
    let (origin, [lander, other]) = shared(AT_ONCE);
    let before = origin.log_head("child");
    land(&lander, "child");
    let page = lander.show("child");
    sync(&lander);
    origin.move_log("child", before);
    sync(&other);
    assert!(!origin.has_log("child"));
    assert_eq!(other.show("child"), page);
}

/// Someone else's write reaches origin between this device's look at the log and its move.
#[test]
fn losing_a_race_with_a_write_moves_nothing() {
    let (origin, [lander, writer]) = shared(AT_ONCE);
    land(&lander, "child");
    lander.cabaret.sync().unwrap();
    // Given back a ref, and so to be moved again.
    lander.cabaret.add_owner(&id("child"), &owner("first")).unwrap();
    sync(&writer);
    writer.cabaret.add_owner(&id("child"), &owner("second")).unwrap();
    lander.before_archiving(&format!(
        "git --git-dir='{}' push --quiet --force origin refs/cabaret/changes/child",
        writer.repo_dir()
    ));
    sync(&lander);
    assert!(origin.has_log("child"));

    lander.before_archiving("true");
    sync(&lander);
    sync(&writer);
    for clone in [&lander, &writer] {
        let owners = clone.snapshot("child").owners;
        assert!(owners.contains(&owner("first")) && owners.contains(&owner("second")), "{owners:?}");
    }
    assert!(!origin.has_log("child"));
}

/// Nothing would then tell later commits from what was archived.
#[test]
fn archive_that_does_not_say_what_it_left_stays() {
    let (origin, [clone]) = shared(AT_ONCE);
    let archived = clone.log_commit(&[clone.log_head("child")], 1000, &[LogAction::Archive { tip: None }]);
    clone.move_log("child", archived);
    sync(&clone);
    sync(&clone);
    assert!(origin.has_log("child") && origin.branch_tip("child").is_some());
}

/// `child` was archived long ago, and only in one of two repositories commented on since.
#[test]
fn event_without_actions_keeps_the_log_from_being_quiet() {
    let place = EventPlace { forge_change: ForgeChangeId(1), nth: 0 };
    let comment = ForgeEvent {
        id: "IC_1".parse().unwrap(),
        place,
        author: alice(),
        by_app: false,
        time: 2000,
        actions: Vec::new(),
    };
    for events in [vec![], vec![comment]] {
        let (origin, [clone]) = shared(AFTER_A_MONTH);
        archive_long_ago(&clone);
        clone.cabaret.import_forge_events(&id("child"), &events).unwrap();
        sync(&clone);
        assert_eq!(origin.has_log("child"), !events.is_empty());
    }
}

#[test]
fn branch_moved_to_what_landed_it_stays() {
    let (origin, [clone]) = shared(AT_ONCE);
    land(&clone, "child");
    // The land reaches origin, and the archive does not.
    clone.before_archiving("exit 1");
    clone.cabaret.sync().unwrap_err();
    let main = origin.tip("main");
    origin.move_branch("child", main);
    clone.before_archiving("true");
    sync(&clone);
    assert!(clone.snapshot("child").archived && origin.has_log("child"));
    assert_eq!(origin.branch_tip("child"), Some(main));
}

/// So that git alone can bring back all that was deleted.
#[test]
fn archive_is_written_on_the_logs_and_branches_it_takes_in() {
    let (origin, [clone]) = shared(AT_ONCE);
    land(&clone, "child");
    let (log, branch) = (clone.log_head("child"), clone.tip("child"));
    sync(&clone);
    let (parents, message) = origin.archive_commit();
    assert_eq!(parents, [log, branch]);
    assert_eq!(message, format!("archive\n\n{log} refs/cabaret/changes/child\n{branch} refs/heads/child\n"));
}

#[test]
fn commit_pushed_after_the_move_waits_for_the_change_to_be_unarchived() {
    let (origin, [lander, other]) = shared(AT_ONCE);
    land(&lander, "child");
    sync(&lander);
    let late = origin.commit_on("child", lander.tip("child"), &[("late.txt", "late\n")]);
    for clone in [&other, &lander] {
        sync(clone);
        let child = clone.snapshot("child");
        assert!(child.archived);
        assert_eq!(origin.branch_tip("child"), Some(late));
    }
    lander.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap();
    for clone in [&lander, &other] {
        sync(clone);
        let child = clone.snapshot("child");
        assert!(!child.archived);
        assert_eq!(child.tip, late);
    }
}

/// Whatever order devices write and sync in, all end up having seen every write. The orders are
/// tried at once, as each mostly waits on git.
#[test]
fn every_order_of_syncing_keeps_every_write() {
    thread::scope(|scope| {
        for seed in 0..3 {
            scope.spawn(move || keeps_every_write(seed));
        }
    });
}

fn keeps_every_write(seed: u64) {
    let (_origin, clones) = shared::<3>(AT_ONCE);
    land(&clones[0], "child");
    let mut written = BTreeSet::from([alice()]);
    let mut choose = choices(seed);
    for step in 0..10 {
        let clone = &clones[choose(clones.len())];
        match choose(2) {
            0 => sync(clone),
            _ => {
                let owner = owner(&format!("owner-{step}"));
                clone.cabaret.add_owner(&id("child"), &owner).unwrap();
                written.insert(owner);
            }
        }
    }
    for clone in clones.iter().chain(&clones) {
        sync(clone);
    }
    for clone in &clones {
        let child = clone.snapshot("child");
        assert_eq!(child.owners, written, "seed {seed}");
        assert!(child.archived, "seed {seed}");
    }
}
