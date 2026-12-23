//! Next steps: the first thing standing between a change and landing, as its show page names it.

use std::{collections::BTreeSet, fmt::Write as _};

use cabaret_lib::{
    Hints, HomeSection, Identity, Line, Reviewing, Route, Scope, Segment, Tag,
    log::{ForgeEvent, LogAction},
    safeguard::SafeguardKind,
};
use expect_test::expect;
use nonempty_collections::nebts;

use super::fixture::{Fixture, PLACE, SOLO, alice, bob, carol, id, scene, short_id};

fn next_step(fixture: &Fixture, change: &str) -> String {
    let page = fixture.cabaret.show_text(&id(change)).unwrap().to_string();
    page.lines().find_map(|line| line.strip_prefix("Next step: ")).unwrap().to_owned()
}

#[test]
fn scene_next_steps_up_for_review() {
    let fixture = scene();
    let allow = BTreeSet::from([SafeguardKind::NonOwner]);
    for change in fixture.cabaret.changes().unwrap() {
        fixture.cabaret.set_reviewing(&change, Reviewing::Owners, &allow).unwrap();
    }
    let mut out = String::new();
    for change in fixture.cabaret.changes().unwrap() {
        writeln!(out, "{change}: {}", next_step(&fixture, &change.to_string())).unwrap();
    }
    expect![[r#"
        advanced-parent: [r] review by alice@example.com
        archived: (none)
        behind-child: [r] review by alice@example.com
        child-of-archived: [!pf] fix parents
        co-owned: [r] review by alice@example.com, bob@example.com
        described: [r] review by alice@example.com
        empty: add code
        fork-base: [r] review by alice@example.com
        fork-join: review by carol@example.com
        fork-left: [r] review by alice@example.com
        fork-right: review by bob@example.com
        main: (none)
        single: [r] review by alice@example.com
        stack-bottom: [r] review by alice@example.com
        stack-middle: [r] review by alice@example.com
        stack-top: [r] review by alice@example.com
        unlogged: (none)
    "#]]
    .assert_eq(&out);
}

#[test]
fn unreviewed_change_requests_review_until_up_for_it() {
    let fixture = scene();
    expect!["[!v] request review"].assert_eq(&next_step(&fixture, "single"));
    fixture.request_review("single");
    expect!["[r] review by alice@example.com"].assert_eq(&next_step(&fixture, "single"));
    fixture.review_by_all("single");
    expect!["[r] review by alice@example.com"].assert_eq(&next_step(&fixture, "single"));
}

#[test]
fn change_its_lone_owner_is_done_with_adds_owners_whoever_it_is_up_for_review_by() {
    let fixture = scene();
    fixture.mark_all("single");
    fixture.endorse("single");
    expect!["add owners"].assert_eq(&next_step(&fixture, "single"));
    fixture.review_by_all("single");
    expect!["add owners"].assert_eq(&next_step(&fixture, "single"));
}

#[test]
fn reviewed_change_awaits_endorsement() {
    let fixture = scene();
    fixture.commit("single", &[SOLO]);
    fixture.mark_all("single");
    expect!["[!e] endorsement by alice@example.com"].assert_eq(&next_step(&fixture, "single"));
    fixture.endorse("single");
    fixture.review_by_all("single");
    expect!["[!l] land into main"].assert_eq(&next_step(&fixture, "single"));
}

#[test]
fn reviewed_change_with_several_parents_waits_for_them_to_land() {
    let fixture = scene();
    fixture.cabaret.add_owner(&id("fork-join"), &alice()).unwrap();
    let allow = BTreeSet::from([SafeguardKind::RemovesOthers]);
    fixture.cabaret.remove_owner(&id("fork-join"), &carol(), &allow).unwrap();
    fixture.commit("fork-join", &[SOLO]);
    fixture.mark_all("fork-join");
    fixture.endorse("fork-join");
    fixture.review_by_all("fork-join");
    expect!["[^] land parents fork-left, fork-right"].assert_eq(&next_step(&fixture, "fork-join"));
}

#[test]
fn crs_are_fixed_before_anything_but_review_of_your_own() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("change", "main", &alice());
    fixture.cabaret.add_owner(&id("change"), &bob()).unwrap();
    fixture.commit("change", &[("file.txt", "CR(bob@example.com for alice@example.com): rename\n")]);
    fixture.commit("main", &[("other.txt", "other\n")]);
    expect!["CR fixes by alice@example.com"].assert_eq(&next_step(&fixture, "change"));
    fixture.request_review("change");
    expect!["CR fixes by alice@example.com"].assert_eq(&next_step(&fixture, "change"));

    fixture.cabaret.set_config(Scope::Local, &bob()).unwrap();
    expect!["[r] review by alice@example.com, bob@example.com"].assert_eq(&next_step(&fixture, "change"));
    fixture.mark_all("change");
    expect!["CR fixes by alice@example.com"].assert_eq(&next_step(&fixture, "change"));

    fixture.commit("change", &[("file.txt", "CR-soon(bob@example.com for alice@example.com): rename\n")]);
    fixture.mark_all("change");
    expect!["[!e] endorsement by alice@example.com, bob@example.com"].assert_eq(&next_step(&fixture, "change"));
}

#[test]
fn crs_are_fixed_before_landing() {
    let fixture = scene();
    fixture.commit("single", &[SOLO, ("asks.txt", "CR: finish\n")]);
    fixture.mark_all("single");
    fixture.endorse("single");
    fixture.review_by_all("single");
    expect!["CR fixes by alice@example.com"].assert_eq(&next_step(&fixture, "single"));
    fixture.commit("single", &[("asks.txt", "finished\n")]);
    fixture.mark_all("single");
    expect!["[!l] land into main"].assert_eq(&next_step(&fixture, "single"));
}

/// `child` rebased onto a conflicting `main`, and `grandchild` forked from `child` before that.
fn conflicted() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.create("grandchild", "child", &alice());
    fixture.commit("grandchild", &[("grandchild.txt", "grandchild\n")]);
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    fixture
}

#[test]
fn conflict_markers_are_resolved_first() {
    let fixture = conflicted();
    expect!["resolve conflicts in greeting.txt"].assert_eq(&next_step(&fixture, "child"));
}

#[test]
fn page_leads_to_each_conflict_until_resolved() {
    let fixture = Fixture::new();
    let lines = |first: &str, last: &str| format!("{first}\n\nkept\nkept\nkept\nkept\n\n{last}\n");
    fixture.root("main", &[("greeting.txt", &lines("hello", "bye"))]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", &lines("hi", "ciao"))]);
    fixture.commit("main", &[("greeting.txt", &lines("hey", "later"))]);
    fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    let below_description = || {
        let page = fixture.cabaret.show_text(&id("child")).unwrap().to_string();
        page.split_once("(no description)").unwrap().1.trim().to_owned()
    };
    expect![[r#"
        Conflicts:
        greeting.txt:1
        greeting.txt:14"#]]
    .assert_eq(&below_description());
    fixture.commit("child", &[("greeting.txt", &lines("hi", "ciao"))]);
    expect![[""]].assert_eq(&below_description());
}

/// Review and endorse `change` as its lone owner, so that only catching up with its parents is
/// left before it lands.
fn finish(fixture: &Fixture, change: &str) {
    fixture.mark_all(change);
    fixture.endorse(change);
    fixture.review_by_all(change);
}

#[test]
fn rebase_waits_for_parent_conflicts() {
    let fixture = conflicted();
    finish(&fixture, "grandchild");
    expect!["[^] resolve conflicts in child"].assert_eq(&next_step(&fixture, "grandchild"));
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    expect!["[!r] rebase onto child"].assert_eq(&next_step(&fixture, "grandchild"));
}

#[test]
fn conflict_between_parents_is_resolved_in_their_join() {
    let fixture = Fixture::new();
    fixture.root("main", &[("file.txt", "original\n")]);
    fixture.create("left", "main", &alice());
    fixture.commit("left", &[("file.txt", "left\n")]);
    fixture.create("right", "main", &alice());
    fixture.commit("right", &[("file.txt", "right\n")]);
    fixture.cabaret.create(&id("join"), "join", &nebts![id("left"), id("right")], &alice(), &short_id()).unwrap();
    expect!["resolve conflicts in file.txt"].assert_eq(&next_step(&fixture, "join"));
}

#[test]
fn unfixed_parents_are_fixed_first() {
    let fixture = conflicted();
    fixture.archive("child");
    expect!["[!pf] fix parents"].assert_eq(&next_step(&fixture, "grandchild"));
    fixture.cabaret.fix_parents(&id("grandchild"), &BTreeSet::from([SafeguardKind::BaseMoves])).unwrap();
    finish(&fixture, "grandchild");
    expect!["[!r] rebase onto main"].assert_eq(&next_step(&fixture, "grandchild"));
}

#[test]
fn rebase_comes_after_own_tasks_and_before_waiting_on_others() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[("main.txt", "main\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.cabaret.add_owner(&id("child"), &bob()).unwrap();
    fixture.commit("main", &[("main.txt", "moved\n")]);

    expect!["[!v] request review"].assert_eq(&next_step(&fixture, "child"));
    fixture.mark_all("child");
    fixture.endorse("child");
    expect!["[!r] rebase onto main"].assert_eq(&next_step(&fixture, "child"));

    fixture.cabaret.set_config(Scope::Local, &bob()).unwrap();
    expect!["[r] review by bob@example.com"].assert_eq(&next_step(&fixture, "child"));
}

#[test]
fn trunk_with_no_origin_is_searched_in_its_latest_commit_alone() {
    let fixture = Fixture::new();
    fixture.root("main", &[("markers.txt", "<<<<<<< not a conflict\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.commit("main", &[("main.txt", "main\n")]);
    finish(&fixture, "child");
    expect!["[!r] rebase onto main"].assert_eq(&next_step(&fixture, "child"));
}

#[test]
fn hidden_hints_leave_keys_out() {
    let mut fixture = scene();
    fixture.cabaret.set_config(Scope::Local, &Hints::Hidden).unwrap();
    expect!["fix parents"].assert_eq(&next_step(&fixture, "child-of-archived"));
}

/// Have `change`'s forge change see `action` happen at `time`.
fn forge_event(fixture: &Fixture, change: &str, time: i64, action: LogAction) {
    let event = ForgeEvent {
        id: format!("event-{time}").parse().unwrap(),
        place: PLACE,
        author: Identity("github:merge-queue".into()),
        time,
        actions: vec![action],
    };
    fixture.cabaret.import_forge_events(&id(change), &[event]).unwrap();
}

#[test]
fn change_in_its_forges_merge_queue_waits_there_until_dropped() {
    let fixture = scene();
    fixture.commit("single", &[SOLO]);
    fixture.mark_all("single");
    fixture.endorse("single");
    fixture.review_by_all("single");
    forge_event(&fixture, "single", 10, LogAction::Enqueue);
    expect!["queued to land into main"].assert_eq(&next_step(&fixture, "single"));
    forge_event(&fixture, "single", 20, LogAction::Dequeue { reason: Some("failed_checks".into()) });
    expect!["[!l] dropped from the merge queue (failed_checks); land again into main"]
        .assert_eq(&next_step(&fixture, "single"));
    forge_event(&fixture, "single", 30, LogAction::Enqueue);
    expect!["queued to land into main"].assert_eq(&next_step(&fixture, "single"));
}

#[test]
fn queued_change_waits_on_its_queue_whatever_else_it_lacks() {
    let fixture = scene();
    forge_event(&fixture, "single", 10, LogAction::Enqueue);
    expect!["queued to land into main"].assert_eq(&next_step(&fixture, "single"));
}

/// The lines of the page of `route` that lead to a change by naming it, without their hashes, which
/// differ from run to run.
fn naming(fixture: &Fixture, route: &Route) -> String {
    let names = |segment: &Segment| segment.tag == Some(Tag::ChangeId) && segment.target.is_some();
    let text = |line: &Line| -> String {
        let shown = line.segments.iter().filter(|segment| segment.tag != Some(Tag::Revision));
        shown.map(|segment| segment.text.as_str()).collect::<String>().trim_start().to_owned() + "\n"
    };
    let page = fixture.cabaret.page_text(route).unwrap();
    page.lines.iter().filter(|line| line.segments.iter().any(names)).map(text).collect()
}

#[test]
fn pages_call_changes_by_title() {
    let fixture = Fixture::new();
    fixture.root("main", &[SOLO]);
    for (parent, title) in [("walnut-ember", "Parse roles"), ("cobalt-fern", "Read config")] {
        fixture.create(parent, "main", &alice());
        fixture.cabaret.set_title(&id(parent), Some(title.into()), &BTreeSet::new()).unwrap();
    }
    fixture.create("child", "walnut-ember", &alice());
    fixture.cabaret.add_parent(&id("child"), &id("cobalt-fern"), &BTreeSet::new()).unwrap();
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.commit("walnut-ember", &[("roles.txt", "roles\n")]);
    fixture.request_review("child");
    fixture.mark_all("child");
    fixture.endorse("child");
    expect![[r#"
        Parents: “Read config”, “Parse roles”
        Bases:   behind “Parse roles”
        Next step: [!r] rebase onto “Parse roles”
    "#]]
    .assert_eq(&naming(&fixture, &Route::Show { change: id("child"), land: None }));
    expect![[r#"
        ╰┴─○   child      rebase onto “Parse roles”
    "#]]
    .assert_eq(&naming(&fixture, &Route::Home { section: HomeSection::Outbox }));
}

#[test]
fn change_kept_behind_origin_is_synced_before_it_is_reviewed() {
    let origin = Fixture::bare();
    origin.root("main", &[("greeting.txt", "hello\n")]);
    origin.create("child", "main", &alice());
    origin.commit("child", &[("child.txt", "child\n")]);
    origin.request_review("child");
    let clone = Fixture::with_origin(&origin);
    clone.cabaret.sync().unwrap();
    clone.checkout("child");
    clone.write("greeting.txt", "hello, bob\n");
    origin.commit("child", &[("child.txt", "grown\n")]);
    expect!["review by alice@example.com"].assert_eq(&next_step(&clone, "child"));
    clone.cabaret.sync().unwrap();
    expect!["sync with origin"].assert_eq(&next_step(&clone, "child"));
    clone.write("greeting.txt", "hello\n");
    clone.cabaret.sync().unwrap();
    expect!["review by alice@example.com"].assert_eq(&next_step(&clone, "child"));
    clone.commit("child", &[("child.txt", "ahead\n")]);
    expect!["review by alice@example.com"].assert_eq(&next_step(&clone, "child"));
}
