//! The logs of quiet changes moving into origin's archive, and what devices that did not see it
//! happen do to it.

use std::collections::BTreeSet;

use cabaret_lib::{Actor, Identity, log::LogAction};
use expect_test::expect;

use super::fixture::{Fixture, alice, id};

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

const AT_ONCE: &str = "minimum-owners = 1\nquiet-days = 0\n";

fn sync(clone: &Fixture) {
    let apart = clone.cabaret.sync().unwrap().apart;
    assert!(apart.is_empty(), "{apart:?}");
}

fn land(fixture: &Fixture, change: &str) { fixture.cabaret.land(&id(change), &BTreeSet::new()).unwrap(); }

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
    let (origin, [clone]) = shared("minimum-owners = 1\n");
    land(&clone, "child");
    sync(&clone);
    assert!(origin.has_log("child") && clone.has_log("child"));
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
    let (origin, [lander, behind]) = shared("minimum-owners = 1\n");
    land(&lander, "child");
    lander.commit("main", &[(".cabaret/config.toml", AT_ONCE)]);
    lander.checkout("main");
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

/// As logs of the first format have it, and a pull request closed unmerged.
#[test]
fn archive_that_does_not_say_what_it_left_is_made_to() {
    let (origin, [clone, other]) = shared(AT_ONCE);
    let tip = clone.tip("child");
    let archived = clone.log_commit(&[clone.log_head("child")], 1000, &[LogAction::Archive { tip: None }]);
    clone.move_log("child", archived);
    sync(&clone);
    assert_eq!(origin.branch_tip("child"), None);
    sync(&other);
    assert_eq!(other.branch_tip("child"), None);
    assert_eq!(other.tip("child"), tip);
}

#[test]
fn commit_pushed_after_the_move_reopens_the_change() {
    let (origin, [lander, other]) = shared(AT_ONCE);
    land(&lander, "child");
    sync(&lander);
    let late = origin.commit_on("child", lander.tip("child"), &[("late.txt", "late\n")]);
    for clone in [&other, &lander] {
        sync(clone);
        let child = clone.snapshot("child");
        assert!(!child.archived);
        assert_eq!(child.tip, late);
    }
}

/// Whatever order devices write and sync in, all end up having seen every write.
#[test]
fn every_order_of_syncing_keeps_every_write() {
    for seed in 0..3_u64 {
        let (_origin, clones) = shared::<3>(AT_ONCE);
        land(&clones[0], "child");
        let mut written = BTreeSet::from([alice()]);
        let mut state = seed;
        let mut choose = |among: usize| {
            // Knuth's MMIX generator, whose high bits are the random ones.
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(state >> 33).unwrap() % among
        };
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
}
