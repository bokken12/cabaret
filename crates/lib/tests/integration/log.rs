//! The log's commit graph: how writes that did and did not see each other fold, and the
//! revisions a log commit keeps as parents.

use std::collections::BTreeSet;

use cabaret_lib::{
    RevisionId,
    log::{Format, LogAction},
};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, choices, id, short};

/// `child` on `main`, its log holding just its creation.
fn child() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture
}

fn title(title: &str) -> LogAction { LogAction::SetTitle { title: Some(title.into()) } }

fn mark(revision: RevisionId) -> LogAction {
    LogAction::Mark { reviewer: alice(), file: "greeting.txt".parse().unwrap(), revision, land: None }
}

#[test]
fn writes_that_did_not_see_each_other_fold_in_time_order() {
    let fixture = child();
    let created = fixture.log_head("child");
    let earlier = fixture.log_commit(&[created], 10, &[title("earlier")]);
    let later = fixture.log_commit(&[created], 20, &[title("later")]);
    let titles: Vec<_> = [[earlier, later], [later, earlier]]
        .into_iter()
        .map(|parents| {
            fixture.move_log("child", fixture.log_commit(&parents, 30, &[]));
            fixture.snapshot("child").title
        })
        .collect();
    expect![[r#"[Some("later"), Some("later")]"#]].assert_eq(&format!("{titles:?}"));
}

#[test]
fn a_write_folds_after_what_it_saw_whatever_its_clock() {
    let fixture = child();
    let created = fixture.log_head("child");
    let seen = fixture.log_commit(&[created], 20, &[title("seen")]);
    let behind = fixture.log_commit(&[seen], 10, &[title("written on a clock running behind")]);
    let concurrent = fixture.log_commit(&[created], 15, &[title("concurrent")]);
    fixture.move_log("child", fixture.log_commit(&[behind, concurrent], 30, &[]));
    expect![[r#"Some("written on a clock running behind")"#]]
        .assert_eq(&format!("{:?}", fixture.snapshot("child").title));
}

#[test]
fn marking_takes_the_marked_revision_as_a_parent() {
    let fixture = child();
    let before = fixture.log_head("child");
    let tip = fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.cabaret.mark(&id("child"), &["greeting.txt".parse().unwrap()], None).unwrap();
    let parents: Vec<_> = fixture
        .parents(fixture.log_head("child"))
        .into_iter()
        .map(|parent| match parent {
            parent if parent == before => "log".into(),
            parent if parent == tip => "tip".into(),
            parent => short(parent),
        })
        .collect();
    expect!["log tip"].assert_eq(&parents.join(" "));
    assert_eq!(fixture.snapshot("child").review[&alice()].values().collect::<Vec<_>>(), [&tip]);
}

#[test]
fn a_log_commit_must_take_what_it_refers_to_as_a_parent() {
    let fixture = child();
    let created = fixture.log_head("child");
    let tip = fixture.commit("child", &[("greeting.txt", "hi\n")]);
    let orphaned = fixture.log_commit(&[created], 10, &[mark(tip)]);
    fixture.move_log("child", orphaned);
    let error = fixture.cabaret.snapshot(&id("child")).unwrap_err();
    expect!["log commit ORPHANED refers to TIP without taking it as a parent"]
        .assert_eq(&format!("{error:?}").replace(&orphaned.to_string(), "ORPHANED").replace(&tip.to_string(), "TIP"));
}

#[test]
fn land_in_first_format_reads_without_its_revision_as_a_parent() {
    let fixture = child();
    let base = fixture.tip("main");
    let tip = fixture.commit("child", &[("greeting.txt", "hi\n")]);
    let landed = fixture.commit("main", &[("greeting.txt", "hi\n")]);
    let stored = format!(
        "{{\"action\":\"land\",\"revision\":\"{tip}\",\"bases\":[\"{base}\"],\"commit\":\"{landed}\"}}\n\
         {{\"action\":\"set-archived\",\"archived\":true}}\n"
    );
    let parents = [fixture.log_head("child"), landed];
    fixture.move_log("child", fixture.stored_commit(Format::V1, &parents, 10, &stored, None));
    let snapshot = fixture.snapshot("child");
    assert!(snapshot.archived);
    assert_eq!(snapshot.landed, Some(landed));
}

#[test]
fn log_commit_in_later_format_takes_newer_cabaret_to_read() {
    let fixture = child();
    let later = fixture.formatted_commit(Some("v4"), &[fixture.log_head("child")], 10);
    fixture.move_log("child", later);
    let error = fixture.cabaret.snapshot(&id("child")).unwrap_err();
    expect!["log commit LATER is written in format v4, which takes a newer Cabaret than this one to read"]
        .assert_eq(&format!("{error:?}").replace(&later.to_string(), "LATER"));
}

#[test]
fn log_commit_naming_no_format_is_refused() {
    let fixture = child();
    let unnamed = fixture.formatted_commit(None, &[fixture.log_head("child")], 10);
    fixture.move_log("child", unnamed);
    let error = fixture.cabaret.snapshot(&id("child")).unwrap_err();
    expect!["log commit UNNAMED has no format"]
        .assert_eq(&format!("{error:?}").replace(&unnamed.to_string(), "UNNAMED"));
}

#[test]
fn edits_already_in_effect_write_nothing() {
    let fixture = child();
    fixture.root("other", &[]);
    let child = id("child");
    let allow = BTreeSet::new();
    let before = fixture.log_head("child");
    fixture.cabaret.remove_owner(&child, &bob(), &allow).unwrap();
    fixture.cabaret.set_owners(&child, &BTreeSet::from([alice()]), &allow).unwrap();
    fixture.cabaret.add_parent(&child, &id("main"), &allow).unwrap();
    fixture.cabaret.remove_parent(&child, &id("other"), &allow).unwrap();
    fixture.cabaret.unarchive(&child, &allow).unwrap();
    fixture.cabaret.set_permanent(&child, false, &allow).unwrap();
    assert_eq!(fixture.log_head("child"), before);
    fixture.cabaret.archive(&child, &allow).unwrap();
    let archived = fixture.log_head("child");
    fixture.cabaret.archive(&child, &allow).unwrap();
    assert_eq!(fixture.log_head("child"), archived);
}

/// A log of one write taking no actions, so that tests choose every later commit's time.
fn started() -> (Fixture, RevisionId) {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let start = fixture.log_commit(&[], 0, &[]);
    fixture.move_log("main", start);
    (fixture, start)
}

#[test]
fn forge_event_folds_after_writes_that_did_not_see_it_whatever_their_clocks() {
    let (fixture, start) = started();
    let renamed = fixture.forge_commit("renamed-1", &[], 20, &[title("forge")]);
    let before = fixture.log_commit(&[start], 10, &[title("before")]);
    let after = fixture.log_commit(&[start], 30, &[title("after")]);
    let titles: Vec<_> = [(before, 15), (before, 40), (after, 25), (after, 40)]
        .into_iter()
        .map(|(local, joined)| {
            fixture.move_log("main", fixture.log_commit(&[local, renamed], joined, &[]));
            fixture.snapshot("main").title
        })
        .collect();
    expect![[r#"[Some("forge"), Some("forge"), Some("forge"), Some("forge")]"#]].assert_eq(&format!("{titles:?}"));
}

#[test]
fn write_folds_after_forge_event_it_joined_whatever_its_clock() {
    let (fixture, start) = started();
    let renamed = fixture.forge_commit("renamed-1", &[], 20, &[title("forge")]);
    let joined = fixture.log_commit(&[start, renamed], 5, &[]);
    fixture.move_log("main", fixture.log_commit(&[joined], 10, &[title("written on a clock running behind")]));
    expect![[r#"Some("written on a clock running behind")"#]]
        .assert_eq(&format!("{:?}", fixture.snapshot("main").title));
}

#[test]
fn forge_events_fold_in_time_order_whichever_was_joined_first() {
    let (fixture, start) = started();
    let written = fixture.log_commit(&[start], 100, &[title("written here")]);
    let echoed = fixture.forge_commit("renamed-1", &[], 20, &[title("written here")]);
    let renamed = fixture.forge_commit("renamed-2", &[], 30, &[title("renamed on forge")]);
    let titles: Vec<_> = [(echoed, renamed), (renamed, echoed)]
        .into_iter()
        .map(|(first, second)| {
            let joined = fixture.log_commit(&[written, first], 110, &[]);
            fixture.move_log("main", fixture.log_commit(&[joined, second], 120, &[]));
            fixture.snapshot("main").title
        })
        .collect();
    expect![[r#"[Some("renamed on forge"), Some("renamed on forge")]"#]].assert_eq(&format!("{titles:?}"));
}

#[test]
fn forge_event_recorded_twice_folds_once() {
    let (fixture, start) = started();
    let recorded = |seen: &str| fixture.forge_commit("opened-1", &[], 20, &[title(seen)]);
    let (one, other) = (recorded("one"), recorded("other"));
    let titles: Vec<_> = [(one, other), (other, one)]
        .into_iter()
        .map(|(here, elsewhere)| {
            let joined = fixture.log_commit(&[start, here], 30, &[]);
            let retitled = fixture.log_commit(&[joined], 40, &[title("written knowing of it")]);
            fixture.move_log("main", fixture.log_commit(&[retitled, elsewhere], 50, &[]));
            fixture.snapshot("main").title
        })
        .collect();
    expect![[r#"[Some("written knowing of it"), Some("written knowing of it")]"#]].assert_eq(&format!("{titles:?}"));
}

#[test]
fn forge_event_cannot_have_been_written_on_other_commits() {
    let (fixture, start) = started();
    let based = fixture.forge_commit("renamed-1", &[start], 20, &[title("forge")]);
    fixture.move_log("main", based);
    let error = fixture.cabaret.snapshot(&id("main")).unwrap_err();
    expect!["log commit BASED records a forge event, so cannot have been written on other commits"]
        .assert_eq(&format!("{error:?}").replace(&based.to_string(), "BASED"));
}

/// Whatever order devices write in and hear of each other in, all that have seen every write read
/// the same.
#[test]
fn every_order_of_merging_folds_alike() {
    let fixture = child();
    fixture.create("other", "main", &alice());
    let start = fixture.log_head("child");
    let revisions = ["hi\n", "hey\n"].map(|text| fixture.commit("child", &[("greeting.txt", text)]));
    for seed in 0..50 {
        let mut choose = choices(seed);
        let mut heads = [start; 3];
        for step in 0..16 {
            let device = choose(3);
            let head = heads[device];
            // Few enough times that some tie.
            let time = i64::try_from(choose(8)).unwrap();
            heads[device] = match choose(4) {
                0 => fixture.log_commit(&[head, heads[(device + 1 + choose(2)) % 3]], time, &[]),
                1 => {
                    // Few enough events that devices import the same ones.
                    let event = choose(6);
                    let action = match event {
                        0 | 1 => title(&format!("forge {event}")),
                        2 => LogAction::MarkAll { reviewer: alice(), revision: revisions[0] },
                        3 => LogAction::Archive { tip: None },
                        4 => LogAction::Unarchive,
                        _ => LogAction::RemoveParent { parent: id("main") },
                    };
                    let revisions: Vec<_> = action.revisions().collect();
                    let happened = i64::try_from(event / 2).unwrap();
                    let imported = fixture.forge_commit(&format!("event-{event}"), &revisions, happened, &[action]);
                    fixture.log_commit(&[head, imported], time, &[])
                }
                _ => {
                    let revision = revisions[choose(2)];
                    let parent = id(["main", "other"][choose(2)]);
                    let action = match choose(8) {
                        0 => title(&format!("write {step}")),
                        1 => LogAction::AddOwner { owner: bob() },
                        2 => LogAction::RemoveOwner { owner: bob() },
                        3 => LogAction::AddParent { parent },
                        4 => LogAction::RemoveParent { parent },
                        5 => mark(revision),
                        6 => LogAction::Archive { tip: Some(revision) },
                        _ => LogAction::Unarchive,
                    };
                    let parents: Vec<_> = [head].into_iter().chain(action.revisions()).collect();
                    fixture.log_commit(&parents, time, &[action])
                }
            };
        }
        let [a, b, c] = heads;
        let mut read = |[one, two, three]: [RevisionId; 3]| {
            let time = i64::try_from(choose(8)).unwrap();
            let joined = fixture.log_commit(&[one, two], time, &[]);
            fixture.move_log("child", fixture.log_commit(&[joined, three], time, &[]));
            fixture.snapshot("child")
        };
        let folded = read([a, b, c]);
        for order in [[b, a, c], [c, b, a], [a, c, b]] {
            assert_eq!(read(order), folded, "seed {seed}");
        }
    }
}
