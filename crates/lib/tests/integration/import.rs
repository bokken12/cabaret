//! Importing a forge change's events into a change's log, and a pull request's history as them.

use std::{collections::BTreeSet, fmt::Write as _};

use cabaret_forge::github::{PullRequest, Response, Updated};
use cabaret_lib::{
    ForgeChangeId, Identity,
    log::{EventPlace, ForgeEvent, LogAction},
};
use expect_test::expect;
use nonempty_collections::NEBTreeSet;

use super::fixture::{Fixture, PLACE, alice, id};

fn renamed(event: &str, time: i64, title: &str) -> ForgeEvent {
    ForgeEvent {
        id: event.parse().unwrap(),
        place: PLACE,
        author: Identity("github:carol".into()),
        time,
        actions: vec![LogAction::SetTitle { title: Some(title.into()) }],
    }
}

fn described(event: &str, time: i64, description: Option<&str>) -> ForgeEvent {
    ForgeEvent {
        id: event.parse().unwrap(),
        place: PLACE,
        author: Identity("github:carol".into()),
        time,
        actions: vec![LogAction::SetDescription { description: description.map(str::to_owned) }],
    }
}

/// `child` on `main`, described, its log otherwise holding just its creation.
fn child() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.cabaret.set_description(&id("child"), Some("Described.".into())).unwrap();
    fixture
}

#[test]
fn joins_events_to_log_keeping_description() {
    let fixture = child();
    fixture.cabaret.import_forge_events(&id("child"), &[renamed("renamed-1", 20, "Renamed on forge")]).unwrap();
    expect![[r#"
        message "import\n"
        actions.jsonl ""
        description.md "Described."
        format "v3"
    "#]]
    .assert_eq(&fixture.metadata("child"));
    let [_, event] = fixture.parents(fixture.log_head("child"))[..] else { panic!("one event was joined") };
    expect![[r#"
        message "{\"action\":\"set-title\",\"title\":\"Renamed on forge\"}\n"
        actions.jsonl "{\"action\":\"set-title\",\"title\":\"Renamed on forge\"}\n"
        description.md ""
        forge-event "{\"id\":\"renamed-1\",\"forge-change\":1,\"nth\":0}"
        format "v3"
    "#]]
    .assert_eq(&fixture.metadata_at(event));
    expect![[r#"Some("Renamed on forge")"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").title));
}

#[test]
fn event_is_same_commit_whatever_log_imports_it() {
    let event = renamed("renamed-2", 30, "Renamed");
    let fresh = child();
    let written = child();
    written.cabaret.set_title(&id("child"), Some("Titled here".into()), &BTreeSet::new()).unwrap();
    written.cabaret.import_forge_events(&id("child"), &[renamed("renamed-1", 20, "Renamed before")]).unwrap();
    let plain = Fixture::new();
    plain.root("main", &[]);
    plain.branch("child", "main");

    let imported: Vec<_> = [&fresh, &written, &plain]
        .into_iter()
        .map(|fixture| {
            fixture.cabaret.import_forge_events(&id("child"), std::slice::from_ref(&event)).unwrap();
            let head = fixture.log_head("child");
            (*fixture.parents(head).last().unwrap(), head)
        })
        .collect();
    let [(fresh_event, fresh_join), (written_event, written_join), (plain_event, plain_join)] = imported[..] else {
        panic!("three logs imported")
    };
    assert_eq!((fresh_event, fresh_event), (written_event, plain_event));
    // Every device writes it for itself, so not a byte of it may change within a format.
    expect!["b81686ca8b841922d7af86e55158c9acf0b8c401"].assert_eq(&fresh_event.to_string());
    assert!(fresh_join != written_join && written_join != plain_join && fresh_join != plain_join);
}

#[test]
fn events_of_one_second_happen_in_the_forges_order() {
    let fixture = child();
    let nth = |nth, event| ForgeEvent { place: EventPlace { nth, ..PLACE }, ..event };
    let mut left = String::new();
    // Several, as a tie broken by hash could go the right way for one.
    for time in 20..26 {
        let events = [
            nth(1, renamed(&format!("renamed-{time}"), time, "first")),
            nth(2, renamed(&format!("renamed-again-{time}"), time, "last")),
            nth(1, described(&format!("edited-{time}"), time, Some("first"))),
            nth(2, described(&format!("edited-again-{time}"), time, Some(&format!("last at {time}")))),
        ];
        fixture.cabaret.import_forge_events(&id("child"), &events).unwrap();
        let snapshot = fixture.snapshot("child");
        writeln!(left, "{}, {}", snapshot.title.unwrap(), snapshot.description.unwrap()).unwrap();
    }
    expect![[r#"
        last, last at 20
        last, last at 21
        last, last at 22
        last, last at 23
        last, last at 24
        last, last at 25
    "#]]
    .assert_eq(&left);
}

#[test]
fn events_already_held_write_nothing() {
    let fixture = child();
    let events = [renamed("renamed-1", 20, "Renamed"), renamed("renamed-2", 30, "Renamed again")];
    fixture.cabaret.import_forge_events(&id("child"), &events[..1]).unwrap();
    let one = fixture.log_head("child");
    fixture.cabaret.import_forge_events(&id("child"), &events[..1]).unwrap();
    assert_eq!(fixture.log_head("child"), one);
    fixture.cabaret.import_forge_events(&id("child"), &events).unwrap();
    assert_eq!(fixture.parents(fixture.log_head("child")).len(), 2);
    fixture.cabaret.import_forge_events(&id("child"), &[]).unwrap();
    expect![[r#"Some("Renamed again")"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").title));
}

#[test]
fn starts_log_of_change_without_one() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("plain", "main");
    fixture.cabaret.import_forge_events(&id("plain"), &[renamed("renamed-1", 20, "Renamed")]).unwrap();
    assert_eq!(fixture.parents(fixture.log_head("plain")).len(), 1);
    expect![[r#"Some("Renamed")"#]].assert_eq(&format!("{:?}", fixture.snapshot("plain").title));
}

/// A pull request GitHub answered with, retargeted from `fix-and-commit` to `main` and merged; its
/// head is `rebase-outcome`.
fn retargeted() -> PullRequest {
    let response = include_str!("../../../forge/tests/unit/github_responses/renamed_and_retargeted.json");
    serde_json::from_str::<Response>(response).unwrap().pull_request().unwrap()
}

/// `main` with `fix-and-commit` and `rebase-outcome` plain branches on it.
fn branches() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("fix-and-commit", "main");
    fixture.branch("rebase-outcome", "main");
    fixture
}

#[test]
fn pull_request_history_becomes_change_of_its_head_branch() {
    let fixture = branches();
    fixture.cabaret.import_pull_request(&retargeted(), None).unwrap();
    expect![[r#"
        rebase-outcome
          parents main
          owners github:carol
          endorsers github:carol
          archived
          reviewing owners
          title Report a conflicted rebase as its outcome, not a failure
          base main
          diff (empty)
    "#]]
    .assert_eq(&fixture.describe("rebase-outcome"));
}

/// A pull request with head branch `head`, as listing finds it.
fn listed(head: &str, open: bool, is_cross_repository: bool) -> Updated {
    Updated { number: ForgeChangeId(1), open, head_ref_name: head.into(), is_cross_repository, at: 0 }
}

#[test]
fn closed_pull_request_is_imported_only_into_log_already_there() {
    let fixture = branches();
    let closed = listed("rebase-outcome", false, false);
    assert!(!fixture.cabaret.imports(&closed).unwrap());
    fixture.cabaret.set_title(&id("rebase-outcome"), Some("Titled here".into()), &BTreeSet::new()).unwrap();
    assert!(fixture.cabaret.imports(&closed).unwrap());
    fixture.cabaret.import_pull_request(&retargeted(), None).unwrap();
    expect![[r#"Some("Report a conflicted rebase as its outcome, not a failure")"#]]
        .assert_eq(&format!("{:?}", fixture.snapshot("rebase-outcome").title));
}

#[test]
fn pull_request_from_fork_is_skipped() {
    let fixture = branches();
    assert!(!fixture.cabaret.imports(&listed("rebase-outcome", true, true)).unwrap());
}

#[test]
fn description_set_on_forge_replaces_one_here() {
    let fixture = child();
    fixture
        .cabaret
        .import_forge_events(&id("child"), &[described("edited-1", 20, Some("Edited on forge.\n"))])
        .unwrap();
    expect![[r#"
        message "import\n"
        actions.jsonl ""
        description.md "Edited on forge.\n"
        format "v3"
    "#]]
    .assert_eq(&fixture.metadata("child"));
    let [_, event] = fixture.parents(fixture.log_head("child"))[..] else { panic!("one event was joined") };
    expect![[r#"
        message "{\"action\":\"set-description\",\"description\":\"Edited on forge.\\n\"}\n"
        actions.jsonl "{\"action\":\"set-description\",\"description\":\"Edited on forge.\\n\"}\n"
        description.md ""
        forge-event "{\"id\":\"edited-1\",\"forge-change\":1,\"nth\":0}"
        format "v3"
    "#]]
    .assert_eq(&fixture.metadata_at(event));
}

#[test]
fn latest_description_set_on_forge_is_one_kept() {
    let fixture = child();
    let events = [described("edited-2", 30, Some("Later.")), described("edited-1", 20, Some("Earlier."))];
    fixture.cabaret.import_forge_events(&id("child"), &events).unwrap();
    expect![[r#"Some("Later.")"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").description));
}

#[test]
fn forge_saying_back_earlier_description_leaves_later_one() {
    let fixture = child();
    fixture.cabaret.set_description(&id("child"), Some("Rewritten since.".into())).unwrap();
    fixture.cabaret.import_forge_events(&id("child"), &[described("edited-1", 20, Some("Described."))]).unwrap();
    expect![[r#"Some("Rewritten since.")"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").description));
}

#[test]
fn description_pull_request_opened_with_describes_new_log() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("child", "main");
    let opened = ForgeEvent {
        id: "opened-1".parse().unwrap(),
        place: PLACE,
        author: Identity("github:carol".into()),
        time: 10,
        actions: vec![
            LogAction::AddParent { parent: id("main") },
            LogAction::SetDescription { description: Some("Opened with this.\n".into()) },
        ],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[opened]).unwrap();
    expect![[r#"Some("Opened with this.\n")"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").description));
}

// TODO(joel): a description cleared on the forge should clear it here; see `import` in
// `crates/lib/src/transaction/log.rs`.
#[test]
fn description_cleared_on_forge_stays_here() {
    let fixture = child();
    fixture.cabaret.import_forge_events(&id("child"), &[described("edited-1", 20, None)]).unwrap();
    expect![[r#"Some("Described.")"#]].assert_eq(&format!("{:?}", fixture.snapshot("child").description));
}

#[test]
fn merge_on_forge_records_land_leaving_review_to_do() {
    let fixture = child();
    let base = fixture.tip("main");
    let revision = fixture.commit("child", &[("child.txt", "child\n")]);
    let commit = fixture.commit("main", &[("child.txt", "child\n")]);
    let merged = ForgeEvent {
        id: "merged-1".parse().unwrap(),
        place: PLACE,
        author: Identity("github:carol".into()),
        time: 20,
        actions: vec![
            LogAction::Land { revision, bases: NEBTreeSet::new(base), commit, into: Some(id("main")) },
            LogAction::Archive { tip: Some(revision) },
        ],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[merged]).unwrap();
    let snapshot = fixture.snapshot("child");
    assert!(snapshot.archived);
    assert_eq!(snapshot.landed, Some(commit));
    let left = fixture.cabaret.review_files(&id("child"), &[]).unwrap();
    expect![[r#"["child.txt"]"#]]
        .assert_eq(&format!("{:?}", left.iter().map(|file| file.path().to_string()).collect::<Vec<_>>()));
}

/// Whether importing the pull request GitHub answered `response` with, into a repository holding
/// its head branch, says it was squashed.
fn says_squashed(fixture: &Fixture, response: &str) -> bool {
    let pull_request = serde_json::from_str::<Response>(response).unwrap().pull_request().unwrap();
    let merge_base = pull_request.merge().unwrap().map(|merge| merge.onto);
    fixture.cabaret.import_pull_request(&pull_request, merge_base).unwrap()
}

#[test]
fn squash_on_forge_is_said_once() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("land-squash", "main");
    let response = include_str!("../../../forge/tests/unit/github_responses/squashed.json");
    assert!(says_squashed(&fixture, response));
    assert!(fixture.snapshot("land-squash").archived);
    assert!(!says_squashed(&fixture, response));
}

#[test]
fn merge_commit_on_forge_is_not_squash() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("land-merge", "main");
    assert!(!says_squashed(&fixture, include_str!("../../../forge/tests/unit/github_responses/merged.json")));
    assert!(fixture.snapshot("land-merge").archived);
}

#[test]
fn another_pull_request_from_branch_of_closed_one_opens_its_change() {
    let response = include_str!("../../../forge/tests/unit/github_responses/merged.json");
    let mut closed: serde_json::Value = serde_json::from_str(response).unwrap();
    let pull_request = &mut closed["data"]["repository"]["pullRequest"];
    pull_request["timelineItems"]["nodes"].as_array_mut().unwrap().retain(|item| item["__typename"] == "ClosedEvent");
    let mut another = closed.clone();
    let pull_request = &mut another["data"]["repository"]["pullRequest"];
    pull_request["id"] = "another".into();
    pull_request["createdAt"] = "2026-12-12T00:00:00Z".into();
    pull_request["timelineItems"]["nodes"] = serde_json::json!([]);

    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("land-merge", "main");
    let archived = [closed, another].map(|response| {
        let pull_request = serde_json::from_value::<Response>(response).unwrap().pull_request().unwrap();
        fixture.cabaret.import_pull_request(&pull_request, None).unwrap();
        fixture.snapshot("land-merge").archived
    });
    expect!["[true, false]"].assert_eq(&format!("{archived:?}"));
}

/// A pull request approved at a commit no repository here has.
fn approved_elsewhere() -> PullRequest {
    let response = include_str!("../../../forge/tests/unit/github_responses/reviewed.json").replace(
        r#""state": "APPROVED""#,
        r#""state": "APPROVED", "commit": { "oid": "2222222222222222222222222222222222222222" }"#,
    );
    serde_json::from_str::<Response>(&response).unwrap().pull_request().unwrap()
}

/// A clone of a new origin, holding the head branch of [`approved_elsewhere`].
fn reviewed_clone() -> (Fixture, Fixture) {
    let origin = Fixture::bare();
    let clone = Fixture::with_origin(&origin);
    clone.root("main", &[]);
    clone.branch("highlight-next-step", "main");
    (origin, clone)
}

#[test]
fn approval_of_commit_origin_lost_only_endorses() {
    let (_origin, clone) = reviewed_clone();
    clone.cabaret.import_pull_request(&approved_elsewhere(), None).unwrap();
    expect![[r#"
        highlight-next-step
          parents main
          owners github:alice github:bob
          endorsers github:alice github:bob
          archived
          reviewing owners
          title Highlight the next action beneath the lump of metadata
          base main
          diff (empty)
    "#]]
    .assert_eq(&clone.describe("highlight-next-step"));
}

/// What is imported stays as it was first written, so an approval must not lose its review to a
/// network that is down.
#[test]
fn approval_is_not_imported_while_origin_cannot_be_asked_for_its_commit() {
    let (origin, clone) = reviewed_clone();
    drop(origin);
    let error = clone.cabaret.import_pull_request(&approved_elsewhere(), None).unwrap_err();
    assert!(format!("{error:?}").contains("fetching 2222222222222222222222222222222222222222 from origin failed"));
    assert!(!clone.has_log("highlight-next-step"));
}
