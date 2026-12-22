//! A change whose branch is pushed past where landing or archiving left it, as when someone
//! commits while another lands: open again, for the work that archiving did not know of.

use std::{collections::BTreeSet, fmt::Write};

use cabaret_lib::{Actor, DiffView};
use expect_test::expect;

use super::fixture::{Fixture, alice, id};

/// `child` on `main` at origin, reviewed and endorsed, and two repositories of alice's synced with it.
fn shared() -> (Fixture, [Fixture; 2]) {
    let origin = Fixture::bare();
    origin.solo_root("main", &[]);
    origin.create("child", "main", &alice());
    origin.commit("child", &[("child.txt", "child\n")]);
    origin.mark_all("child");
    origin.endorse("child");
    let clones = [(); 2].map(|()| {
        let mut clone = Fixture::with_origin(&origin);
        clone.cabaret = clone.cabaret.acting_as(Actor::Authenticated(alice()));
        sync(&clone);
        clone
    });
    (origin, clones)
}

fn sync(clone: &Fixture) {
    let apart = clone.cabaret.sync().unwrap().apart;
    assert!(apart.is_empty(), "{apart:?}");
}

fn land(fixture: &Fixture) { fixture.cabaret.land(&id("child"), &BTreeSet::new()).unwrap(); }

/// How `child` reads: whether it is open, and what it holds over `main`.
fn child(fixture: &Fixture) -> String {
    let status = if fixture.snapshot("child").archived { "archived" } else { "open" };
    let mut out = status.to_owned();
    for file in fixture.cabaret.view_files(&id("child"), DiffView::Diff, &[]).unwrap() {
        write!(out, " {}", file.path()).unwrap();
    }
    out
}

#[test]
fn commit_pushed_while_another_lands_leaves_the_change_open_for_it() {
    let (origin, [lander, committer]) = shared();
    land(&lander);
    let late = committer.commit("child", &[("late.txt", "late\n")]);
    sync(&committer);
    sync(&lander);
    sync(&committer);
    for fixture in [&origin, &lander, &committer] {
        assert_eq!(fixture.branch_tip("child"), Some(late));
        expect!["open late.txt"].assert_eq(&child(fixture));
    }

    // Landing the rest closes it again everywhere.
    committer.mark_all("child");
    land(&committer);
    sync(&committer);
    sync(&lander);
    for fixture in [&origin, &lander, &committer] {
        expect!["archived late.txt"].assert_eq(&child(fixture));
        assert_eq!(fixture.text(fixture.tip("main"), "late.txt").as_deref(), Some("late\n"));
    }
}

#[test]
fn commit_pushed_after_a_land_reaches_whoever_had_the_branch_from_before() {
    let (_origin, [lander, behind]) = shared();
    lander.commit("child", &[("more.txt", "more\n")]);
    lander.mark_all("child");
    land(&lander);
    let late = lander.commit("child", &[("late.txt", "late\n")]);
    sync(&lander);
    sync(&behind);
    assert_eq!(behind.branch_tip("child"), Some(late));
    expect!["open late.txt"].assert_eq(&child(&behind));
}

#[test]
fn archiving_closes_what_was_pushed_past() {
    let (_origin, [fixture, _]) = shared();
    fixture.archive("child");
    let late = fixture.commit("child", &[("late.txt", "late\n")]);
    expect!["open child.txt late.txt"].assert_eq(&child(&fixture));
    fixture.archive("child");
    expect!["archived child.txt late.txt"].assert_eq(&child(&fixture));
    fixture.delete_branch("child");
    assert_eq!(fixture.tip("child"), late);
}

/// As when git brings a merged branch up to date rather than deleting it.
#[test]
fn branch_moved_within_its_parent_stays_archived() {
    let (_origin, [fixture, _]) = shared();
    land(&fixture);
    let landed = fixture.tip("child");
    let main = fixture.commit("main", &[("main.txt", "main\n")]);
    fixture.move_branch("child", main);
    expect!["archived child.txt"].assert_eq(&child(&fixture));
    assert_eq!(fixture.tip("child"), landed);
}
