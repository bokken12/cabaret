//! A change as one of its lands left it, whatever has become of the change since.

use std::{collections::BTreeSet, fmt::Write};

use cabaret_lib::{
    Actor, ChangeAt, DiffView, Hints, Identity, Reviewing, RevisionId, Route, Target,
    log::{ForgeEvent, LogAction},
    safeguard::SafeguardKind,
};
use expect_test::expect;
use nonempty_collections::{NEBTreeSet, nebts};

use super::fixture::{Fixture, PLACE, alice, bob, id, landed_into};

/// Land `change`, whoever has yet to review or endorse it, returning the commit that landed it.
fn land(fixture: &Fixture, change: &str) -> RevisionId {
    let allow = BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::Unendorsed, SafeguardKind::ParentUnreviewed]);
    let parent = landed_into(fixture.cabaret.land(&id(change), &allow).unwrap());
    fixture.snapshot(&parent.to_string()).tip
}

/// `change` as the land that `commit` made left it: what of it was set then, and what it brought.
fn at(fixture: &Fixture, change: &str, commit: RevisionId) -> String {
    let words = |items: Vec<String>| items.join(" ");
    let snapshot = match fixture.cabaret.snapshot(ChangeAt { change: &id(change), land: Some(commit) }) {
        Ok(snapshot) => snapshot,
        Err(error) => return format!("error: {error:?}\n").replace(&commit.to_string(), "<commit>"),
    };
    assert_eq!(snapshot.landed, Some(commit));
    let mut out = String::new();
    if let Some(title) = &snapshot.title {
        writeln!(out, "title {title}").unwrap();
    }
    if let Some(description) = &snapshot.description {
        writeln!(out, "description {}", description.trim_end()).unwrap();
    }
    writeln!(out, "parents {}", words(snapshot.parents.iter().map(ToString::to_string).collect())).unwrap();
    writeln!(out, "owners {}", words(snapshot.owners.iter().map(ToString::to_string).collect())).unwrap();
    writeln!(out, "endorsers {}", words(snapshot.endorsers.iter().map(ToString::to_string).collect())).unwrap();
    for (reviewer, files) in &snapshot.review {
        writeln!(out, "reviewed by {reviewer}: {}", words(files.keys().map(ToString::to_string).collect())).unwrap();
    }
    if snapshot.permanent {
        writeln!(out, "permanent").unwrap();
    }
    let diff =
        fixture.cabaret.view_diff(ChangeAt { change: &id(change), land: Some(commit) }, DiffView::Diff, &[]).unwrap();
    assert_eq!(diff.tip, snapshot.tip);
    let files: Vec<String> = diff.files.iter().map(|diff| diff.file.path().to_string()).collect();
    writeln!(out, "diff {}", words(files)).unwrap();
    out
}

fn rooted() -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("shared.txt", "shared\n")]);
    fixture
}

#[test]
fn land_shows_what_the_change_brought_however_its_parent_moves() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.commit("main", &[("before.txt", "before\n")]);
    let commit = land(&fixture, "child");
    fixture.commit("main", &[("after.txt", "after\n"), ("child.txt", "rewritten\n")]);
    expect![[r#"
        title child
        parents main
        owners alice@example.com
        endorsers 
        diff child.txt
    "#]]
    .assert_eq(&at(&fixture, "child", commit));
    let diff =
        fixture.cabaret.view_diff(ChangeAt { change: &id("child"), land: Some(commit) }, DiffView::Diff, &[]).unwrap();
    let (before, after) = fixture.cabaret.sides(&diff.files[0]).unwrap();
    assert!(before.is_none());
    expect![[r#""child\n""#]].assert_eq(&format!("{:?}", String::from_utf8(after.unwrap().data.into()).unwrap()));
}

#[test]
fn land_keeps_what_was_set_then_whatever_is_set_since() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.cabaret.set_title(&id("child"), Some("As landed".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_description(&id("child"), Some("Described before.\n".into())).unwrap();
    fixture.mark_all("child");
    fixture.endorse("child");
    let commit = land(&fixture, "child");

    fixture.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_title(&id("child"), Some("Since renamed".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_description(&id("child"), Some("Described after.\n".into())).unwrap();
    fixture.cabaret.add_owner(&id("child"), &bob()).unwrap();
    fixture.cabaret.unendorse(&id("child")).unwrap();
    fixture.commit("child", &[("later.txt", "later\n")]);
    fixture.mark_all("child");
    expect![[r#"
        title As landed
        description Described before.
        parents main
        owners alice@example.com
        endorsers alice@example.com
        reviewed by alice@example.com: child.txt
        diff child.txt
    "#]]
    .assert_eq(&at(&fixture, "child", commit));
}

#[test]
fn each_land_of_a_permanent_change_shows_only_what_it_added() {
    let fixture = rooted();
    fixture.create("staging", "main", &alice());
    fixture.cabaret.set_permanent(&id("staging"), true, &BTreeSet::new()).unwrap();
    fixture.commit("staging", &[("one.txt", "one\n")]);
    fixture.cabaret.set_title(&id("staging"), Some("First batch".into()), &BTreeSet::new()).unwrap();
    let first = land(&fixture, "staging");

    fixture.commit("main", &[("main.txt", "main\n")]);
    fixture.cabaret.rebase(&id("staging"), None, &BTreeSet::new()).unwrap();
    fixture.commit("staging", &[("two.txt", "two\n"), ("one.txt", "one, revised\n")]);
    fixture.cabaret.set_title(&id("staging"), Some("Second batch".into()), &BTreeSet::new()).unwrap();
    let second = land(&fixture, "staging");
    fixture.commit("staging", &[("three.txt", "three\n")]);

    expect![[r#"
        title First batch
        parents main
        owners alice@example.com
        endorsers 
        permanent
        diff one.txt
    "#]]
    .assert_eq(&at(&fixture, "staging", first));
    expect![[r#"
        title Second batch
        parents main
        owners alice@example.com
        endorsers 
        permanent
        diff one.txt two.txt
    "#]]
    .assert_eq(&at(&fixture, "staging", second));
    let now = fixture.cabaret.view_files(&id("staging"), DiffView::Diff, &[]).unwrap();
    expect![[r#"["three.txt"]"#]]
        .assert_eq(&format!("{:?}", now.iter().map(|file| file.path().to_string()).collect::<Vec<_>>()));
}

#[test]
fn change_reopened_and_landed_again_keeps_both_lands() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    let first = land(&fixture, "child");
    fixture.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("fix.txt", "fix\n")]);
    let second = land(&fixture, "child");
    expect![[r#"
        title child
        parents main
        owners alice@example.com
        endorsers 
        diff child.txt
    "#]]
    .assert_eq(&at(&fixture, "child", first));
    expect![[r#"
        title child
        parents main
        owners alice@example.com
        endorsers 
        diff fix.txt
    "#]]
    .assert_eq(&at(&fixture, "child", second));
}

#[test]
fn land_into_a_change_stays_as_it_was_once_that_change_lands() {
    let fixture = rooted();
    fixture.create("feature", "main", &alice());
    fixture.commit("feature", &[("feature.txt", "feature\n")]);
    fixture.create("part", "feature", &alice());
    fixture.commit("part", &[("part.txt", "part\n")]);
    let part = land(&fixture, "part");
    let feature = land(&fixture, "feature");
    expect![[r#"
        title part
        parents feature
        owners alice@example.com
        endorsers 
        reviewed by alice@example.com: part.txt
        diff part.txt
    "#]]
    .assert_eq(&at(&fixture, "part", part));
    expect![[r#"
        title feature
        parents main
        owners alice@example.com
        endorsers 
        diff feature.txt part.txt
    "#]]
    .assert_eq(&at(&fixture, "feature", feature));
}

#[test]
fn land_with_conflicts_shows_the_change_without_them() {
    let fixture = rooted();
    fixture.create("feature", "main", &alice());
    fixture.commit("feature", &[("feature.txt", "feature\n")]);
    fixture.create("part", "feature", &alice());
    fixture.commit("part", &[("shared.txt", "part's\n")]);
    fixture.commit("feature", &[("shared.txt", "feature's\n")]);
    let allow = BTreeSet::from([
        SafeguardKind::Unreviewed,
        SafeguardKind::Unendorsed,
        SafeguardKind::ParentUnreviewed,
        SafeguardKind::Conflicted,
    ]);
    fixture.cabaret.land(&id("part"), &allow).unwrap();
    let commit = fixture.tip("feature");
    let diff =
        fixture.cabaret.view_diff(ChangeAt { change: &id("part"), land: Some(commit) }, DiffView::Diff, &[]).unwrap();
    let (before, after) = fixture.cabaret.sides(&diff.files[0]).unwrap();
    let text = |file: Option<cabaret_lib::FileVersion>| String::from_utf8(file.unwrap().data.into()).unwrap();
    expect![[r#"("shared\n", "part's\n")"#]].assert_eq(&format!("{:?}", (text(before), text(after))));
}

#[test]
fn squash_on_forge_shows_the_change_as_the_forge_merged_it() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    let base = fixture.tip("main");
    let revision = fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.cabaret.set_title(&id("child"), Some("Squashed".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_description(&id("child"), Some("Described here.\n".into())).unwrap();
    let commit = fixture.commit("main", &[("child.txt", "child\n"), ("other.txt", "other\n")]);
    let merged = ForgeEvent {
        id: "merged-1".parse().unwrap(),
        place: PLACE,
        author: Identity("github:carol".into()),
        time: i64::MAX / 2,
        actions: vec![
            LogAction::Land { revision, bases: NEBTreeSet::new(base), commit, into: Some(id("main")) },
            LogAction::Archive { tip: Some(revision) },
        ],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[merged]).unwrap();
    expect![[r#"
        title Squashed
        description Described here.
        parents main
        owners alice@example.com
        endorsers 
        diff child.txt
    "#]]
    .assert_eq(&at(&fixture, "child", commit));
}

#[test]
fn change_merged_elsewhere_than_its_parent_is_in_what_it_landed_into() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    let bases = NEBTreeSet::new(fixture.tip("main"));
    let revision = fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.create("grandchild", "child", &alice());
    fixture.create("other", "main", &alice());
    // Before the forge hears of the new parent, the change is merged into the old one there.
    let allow = BTreeSet::from([SafeguardKind::UnfixedParents]);
    fixture.cabaret.add_parent(&id("child"), &id("other"), &allow).unwrap();
    fixture.cabaret.remove_parent(&id("child"), &id("main"), &allow).unwrap();
    let commit = fixture.merge("main", "child", &[]);
    let merged = ForgeEvent {
        id: "merged-1".parse().unwrap(),
        place: PLACE,
        author: Identity("github:carol".into()),
        time: i64::MAX / 2,
        actions: vec![
            LogAction::Land { revision, bases, commit, into: Some(id("main")) },
            LogAction::Archive { tip: Some(revision) },
        ],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[merged]).unwrap();
    expect![[r#"
        title child
        parents main
        owners alice@example.com
        endorsers 
        diff child.txt
    "#]]
    .assert_eq(&at(&fixture, "child", commit));

    fixture.cabaret.fix_parents(&id("grandchild"), &BTreeSet::new()).unwrap();
    expect![[r#"{"main"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("grandchild").parents));

    fixture.move_branch("child", commit);
    expect!["true"].assert_eq(&fixture.snapshot("child").archived.to_string());
}

#[test]
fn commit_that_landed_nothing_of_the_change_is_an_error() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.create("other", "main", &alice());
    fixture.commit("other", &[("other.txt", "other\n")]);
    let other = land(&fixture, "other");
    expect![[r#"
        error: child never landed as <commit>
    "#]]
    .assert_eq(&at(&fixture, "child", other));
}

/// `page` with every hash cut short, since they differ from run to run.
fn shown(fixture: &Fixture, route: &Route) -> String {
    let page = fixture.cabaret.page_text(route).unwrap().to_string();
    let hash = |word: &str| word.len() == 40 && word.bytes().all(|byte| byte.is_ascii_hexdigit());
    let line = |line: &str| {
        let words: Vec<&str> =
            line.split(' ').map(|word| if hash(word.trim_end_matches(',')) { "<hash>" } else { word }).collect();
        words.join(" ").trim_end().to_owned()
    };
    page.lines().map(line).collect::<Vec<_>>().join("\n") + "\n"
}

#[test]
fn pages_of_a_land_lead_through_what_landed_in_it() {
    let fixture = rooted();
    fixture.create("feature", "main", &alice());
    fixture.commit("feature", &[("feature.txt", "feature\n")]);
    fixture.create("part", "feature", &alice());
    fixture.cabaret.set_title(&id("part"), Some("Add the part".into()), &BTreeSet::new()).unwrap();
    fixture.commit("part", &[("part.txt", "part\n")]);
    let part = land(&fixture, "part");
    fixture.cabaret.set_description(&id("feature"), Some("Built from parts.\n".into())).unwrap();
    let feature = land(&fixture, "feature");
    fixture.cabaret.unarchive(&id("feature"), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_title(&id("feature"), Some("Since renamed".into()), &BTreeSet::new()).unwrap();

    expect![[r#"
        feature · as landed
         ╭──────────┬────────────┬──────────────╮
         │ overview │ [d] diff 2 │ [r] review 2 │
        ─┘          └────────────┴──────────────┴─

        Id: feature
        Landed in: main
        Landed at: <hash>
        Owners: alice@example.com
        Endorsed by: (none)
        Tip: <hash>
        Bases: <hash>

        Built from parts.

        Landed:
        part Add the part
    "#]]
    .assert_eq(&shown(&fixture, &Route::Show { change: id("feature"), land: Some(feature) }));
    expect![[r#"
        feature · changed files · as landed
         ╭──────────┬────────────┬──────────────╮
         │ overview │ [d] diff 2 │ [r] review 2 │
        ─┴──────────┘            └──────────────┴─

        ○ feature.txt +1
        ○ part.txt +1
    "#]]
    .assert_eq(&shown(&fixture, &Route::Files { view: DiffView::Diff, change: id("feature"), land: Some(feature) }));
    expect![[r#"
        Add the part · as landed
         ╭──────────┬────────────┬──────────────╮
         │ overview │ [d] diff 1 │ [r] review 0 │
        ─┘          └────────────┴──────────────┴─

        Id: part
        Landed in: “Since renamed”
        Landed at: <hash>
        Owners: alice@example.com
        Endorsed by: (none)
        Tip: <hash>
        Bases: <hash>

        (no description)
    "#]]
    .assert_eq(&shown(&fixture, &Route::Show { change: id("part"), land: Some(part) }));
    let diff = fixture
        .cabaret
        .diff_page(ChangeAt { change: &id("part"), land: Some(part) }, DiffView::Diff, &[])
        .unwrap()
        .text(Hints::default())
        .unwrap()
        .to_string();
    expect![[r#"
        Add the part · changed lines · as landed
         ╭──────────┬────────────┬──────────────╮
         │ overview │ [d] diff 1 │ [r] review 0 │
        ─┴──────────┘            └──────────────┴─

        part.txt +1
        @@ -1,0 +1,1 @@
        +part
    "#]]
    .assert_eq(&diff);
    // The land leads to the part as it landed, from the feature as it landed.
    let page = fixture.cabaret.page_text(&Route::Show { change: id("feature"), land: Some(feature) }).unwrap();
    let leads = page.lines.iter().filter_map(|line| line.target.clone());
    let lands: Vec<_> = leads.filter(|target| matches!(target, Target::Change { land: Some(_), .. })).collect();
    assert_eq!(lands, [Target::Change { change: id("part"), context: false, land: Some(part) }]);
}

#[test]
fn land_its_change_does_not_record_is_not_listed() {
    let fixture = rooted();
    fixture.create("recorded", "main", &alice());
    fixture.commit("recorded", &[("recorded.txt", "recorded\n")]);
    land(&fixture, "recorded");
    fixture.create("unrecorded", "main", &alice());
    fixture.commit("unrecorded", &[("unrecorded.txt", "unrecorded\n")]);
    let before = fixture.log_head("unrecorded");
    land(&fixture, "unrecorded");
    // As a Cabaret from before logs recorded lands left it.
    fixture.move_log("unrecorded", before);
    let page = fixture.cabaret.show_text(&id("main")).unwrap().to_string();
    expect![[r#"
        Landed:
        recorded
    "#]]
    .assert_eq(&page[page.find("Landed:").unwrap()..]);
}

/// The files `reviewer` has left of `child`, as it is and as each of `lands` left it.
fn left(fixture: &Fixture, reviewer: &Identity, lands: &[RevisionId]) -> String {
    let cabaret = fixture.cabaret.acting_as(Actor::Authenticated(reviewer.clone()));
    let child = id("child");
    let mut out = String::new();
    for land in std::iter::once(None).chain(lands.iter().copied().map(Some)) {
        let diff = cabaret.view_diff(ChangeAt { change: &child, land }, DiffView::Review, &[]).unwrap();
        let files: Vec<String> = diff.files.iter().map(|diff| diff.file.path().to_string()).collect();
        writeln!(out, "{}: {}", if land.is_some() { "landed" } else { "current" }, files.join(" ")).unwrap();
    }
    out
}

fn mark(fixture: &Fixture, reviewer: &Identity, land: Option<RevisionId>, file: &str) {
    let cabaret = fixture.cabaret.acting_as(Actor::Authenticated(reviewer.clone()));
    cabaret.mark(ChangeAt { change: &id("child"), land }, &[file.parse().unwrap()], None).unwrap();
}

/// `child` on a trunk whose obligations have bob follow everything.
fn followed() -> Fixture {
    let fixture = Fixture::new();
    let obligations = "[[rule]]\nfiles = [\"**\"]\nfollow = \"bob@example.com\"\n";
    fixture.solo_root("main", &[(".cabaret/obligations.toml", obligations)]);
    fixture.create("child", "main", &alice());
    fixture.cabaret.set_permanent(&id("child"), true, &BTreeSet::new()).unwrap();
    fixture
}

#[test]
fn each_landed_version_is_reviewed_apart_from_the_others_and_the_current_one() {
    let fixture = followed();
    fixture.commit("child", &[("shared.txt", "one\n"), ("one.txt", "one\n")]);
    let first = land(&fixture, "child");
    fixture.commit("child", &[("shared.txt", "two\n")]);
    let second = land(&fixture, "child");
    fixture.commit("child", &[("shared.txt", "three\n")]);
    fixture.cabaret.set_reviewing(&id("child"), Reviewing::All, &BTreeSet::new()).unwrap();
    let lands = [first, second];
    expect![[r#"
        current: shared.txt
        landed: one.txt shared.txt
        landed: shared.txt
    "#]]
    .assert_eq(&left(&fixture, &bob(), &lands));

    mark(&fixture, &bob(), None, "shared.txt");
    expect![[r#"
        current: 
        landed: one.txt shared.txt
        landed: shared.txt
    "#]]
    .assert_eq(&left(&fixture, &bob(), &lands));
    mark(&fixture, &bob(), Some(first), "shared.txt");
    expect![[r#"
        current: 
        landed: one.txt
        landed: shared.txt
    "#]]
    .assert_eq(&left(&fixture, &bob(), &lands));
    mark(&fixture, &bob(), Some(second), "shared.txt");
    expect![[r#"
        current: 
        landed: one.txt
        landed: 
    "#]]
    .assert_eq(&left(&fixture, &bob(), &lands));
}

#[test]
fn a_landed_change_and_its_latest_land_share_their_review() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")]);
    mark(&fixture, &alice(), None, "a.txt");
    let commit = land(&fixture, "child");
    expect![[r#"
        current: b.txt c.txt
        landed: b.txt c.txt
    "#]]
    .assert_eq(&left(&fixture, &alice(), &[commit]));
    mark(&fixture, &alice(), None, "b.txt");
    expect![[r#"
        current: c.txt
        landed: c.txt
    "#]]
    .assert_eq(&left(&fixture, &alice(), &[commit]));
    mark(&fixture, &alice(), Some(commit), "c.txt");
    expect![[r#"
        current: 
        landed: 
    "#]]
    .assert_eq(&left(&fixture, &alice(), &[commit]));
}

/// As someone reviewing on a device yet to hear of the land writes, or anyone before marks named
/// lands.
#[test]
fn a_mark_of_the_very_tip_that_landed_counts_for_the_land() {
    let fixture = rooted();
    fixture.create("child", "main", &alice());
    let tip = fixture.commit("child", &[("child.txt", "child\n")]);
    let commit = land(&fixture, "child");
    let action = LogAction::Mark { reviewer: alice(), file: "child.txt".parse().unwrap(), revision: tip, land: None };
    fixture.move_log("child", fixture.log_commit(&[fixture.log_head("child"), tip], i64::from(i32::MAX), &[action]));
    expect![[r#"
        current: 
        landed: 
    "#]]
    .assert_eq(&left(&fixture, &alice(), &[commit]));
}

/// Bob's inbox, then what the page of `child` shows them above its description.
fn asked_of_bob(fixture: &Fixture) -> String {
    let cabaret = fixture.cabaret.acting_as(Actor::Authenticated(bob()));
    let home = cabaret.home_text(&bob()).unwrap().to_string();
    let page = cabaret.show_text(&id("child")).unwrap().to_string();
    let (_, next) = page.split_once("\n\n\n").unwrap();
    let (next, _) = next.split_once("\n\n").unwrap();
    format!("{}\n---\n{next}\n", home.split("\n\nOutbox").next().unwrap())
}

#[test]
fn landed_versions_with_review_left_stay_listed_until_each_is_reviewed() {
    let fixture = followed();
    fixture.cabaret.set_title(&id("child"), Some("First batch".into()), &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("shared.txt", "one\n"), ("one.txt", "one\n")]);
    let first = land(&fixture, "child");
    fixture.cabaret.set_title(&id("child"), Some("Second batch".into()), &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("shared.txt", "two\n")]);
    let second = land(&fixture, "child");
    fixture.cabaret.set_title(&id("child"), Some("Third batch".into()), &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("shared.txt", "three\n")]);
    fixture.cabaret.set_reviewing(&id("child"), Reviewing::All, &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        ◌   main
        ├─○   Third batch               1 file · not blocking
        ├─○   First batch · as landed   2 files · not blocking
        ╰─○   Second batch · as landed  1 file · not blocking
        ---
        Next step: rebase onto main
        Left to review: First batch · as landed  2 files
        Left to review: Second batch · as landed  1 file
    "#]]
    .assert_eq(&asked_of_bob(&fixture));

    let home = fixture.cabaret.home_text(&bob()).unwrap();
    let lands: Vec<_> = home
        .lines
        .iter()
        .filter_map(|line| match &line.target {
            Some(Target::Change { change, land: Some(land), .. }) => Some((change.clone(), *land)),
            _ => None,
        })
        .collect();
    assert_eq!(lands, [(id("child"), first), (id("child"), second)]);

    mark(&fixture, &bob(), None, "shared.txt");
    mark(&fixture, &bob(), Some(second), "shared.txt");
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   First batch · as landed  2 files · not blocking
        ---
        Next step: rebase onto main
        Left to review: First batch · as landed  2 files
    "#]]
    .assert_eq(&asked_of_bob(&fixture));
}

/// While it stands where it landed, the change's own row is the landed version's.
#[test]
fn a_landed_change_is_listed_once_until_it_is_reopened() {
    let fixture = followed();
    fixture.cabaret.set_permanent(&id("child"), false, &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("one.txt", "one\n")]);
    land(&fixture, "child");
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   child  1 file · not blocking
        ---
        Next step: (none)
    "#]]
    .assert_eq(&asked_of_bob(&fixture));
    fixture.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   child · as landed  1 file · not blocking
        ---
        Next step: add code
        Left to review: child · as landed  1 file
    "#]]
    .assert_eq(&asked_of_bob(&fixture));
}

/// Bob's inbox on `child`, landed once long ago and again now, reopened since: what is left of each
/// stays there until it has gone quiet, which the older has unless Bob has marked some of it since.
#[test]
fn review_left_on_a_land_leaves_home_once_it_goes_quiet() {
    let fixture = followed();
    let inbox = || fixture.cabaret.home_text(&bob()).unwrap().to_string().split("\n\n").next().unwrap().to_owned();
    let base = fixture.tip("main");
    let old = fixture.commit("child", &[("one.txt", "one\n"), ("two.txt", "two\n")]);
    let commit = fixture.merge("main", "child", &[]);
    let action = LogAction::Land { revision: old, bases: nebts![base], commit, into: Some(id("main")) };
    fixture.move_log("child", fixture.log_commit(&[fixture.log_head("child"), old, commit], 1000, &[action]));
    fixture.commit("child", &[("three.txt", "three\n")]);
    land(&fixture, "child");
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   child · as landed  1 file · not blocking"#]]
    .assert_eq(&inbox());

    mark(&fixture, &bob(), Some(commit), "one.txt");
    expect![[r#"
        Inbox
        ◌   main
        ├─○   child · as landed  1 file · not blocking
        ╰─○   child · as landed  1 file · not blocking"#]]
    .assert_eq(&inbox());

    fixture.commit("main", &[(".cabaret/config.toml", "minimum-owners = 1\nquiet-days = 0\n")]);
    expect![[r#"
        Inbox
        nothing waiting on bob@example.com"#]]
    .assert_eq(&inbox());
}
