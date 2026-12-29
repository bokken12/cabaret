//! Review across a land: what a reviewer read in the change is not theirs to read again in the
//! parent it landed into, and what they had left of the change stays theirs to read in it.

use std::collections::BTreeSet;

use cabaret_forge::github::{PullRequest, Response};
use cabaret_lib::{DiffView, Identity, RevisionId, Scope, safeguard::SafeguardKind};
use expect_test::expect;

use super::{
    fixture::{Fixture, PAIR, alice, bob, id, landed_into, outcome, short},
    view_diff::view_diff,
};

/// `mid` lands into the root `main` and `child` into `mid`. Alice owns both, and each adds a file.
fn stack() -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", &[("shared.txt", "shared\n")]);
    fixture.create("mid", "main", &alice());
    fixture.commit("mid", &[("mid.txt", "mid\n")]);
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture
}

fn review(fixture: &Fixture, change: &str) {
    fixture.mark_all(change);
    fixture.endorse(change);
}

fn act_as(fixture: &mut Fixture, identity: &Identity) { fixture.cabaret.set_config(Scope::Local, identity).unwrap(); }

/// The files of `change` the fixture's identity has left to review.
fn left(fixture: &Fixture, change: &str) -> String {
    let files = fixture.cabaret.view_files(&id(change), DiffView::Review, &[]).unwrap();
    format!("{:?}", files.iter().map(|file| file.path().to_string()).collect::<Vec<_>>())
}

fn land(fixture: &Fixture, change: &str, allow: &[SafeguardKind]) -> String {
    outcome(fixture.cabaret.land(&id(change), &allow.iter().copied().collect::<BTreeSet<_>>()), |landing| {
        format!("landed into {}", landed_into(landing))
    })
}

/// What the latest write to `change`'s log did, naming the revisions in `names`.
fn wrote(fixture: &Fixture, change: &str, names: &[(&str, RevisionId)]) -> String {
    names.iter().fold(fixture.metadata(change), |text, (name, revision)| text.replace(&revision.0.to_string(), name))
}

/// The inbox of `viewer`'s home page.
fn awaiting(fixture: &Fixture, viewer: &Identity) -> String {
    let page = fixture.cabaret.home_text(viewer).unwrap().to_string();
    format!("{}\n", page.split_once("\n\nOutbox").unwrap().0)
}

const UNREVIEWED: [SafeguardKind; 2] = [SafeguardKind::Unreviewed, SafeguardKind::Unendorsed];

#[test]
fn reviewed_change_is_reviewed_in_reviewed_parent() {
    let fixture = stack();
    review(&fixture, "mid");
    review(&fixture, "child");
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[]));
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn unreviewed_change_keeps_its_review_out_of_reviewed_parent() {
    let fixture = stack();
    review(&fixture, "mid");
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &UNREVIEWED));
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
    expect![[r#"["child.txt"]"#]].assert_eq(&left(&fixture, "child"));
}

#[test]
fn unreviewed_change_is_read_as_part_of_unreviewed_parent() {
    let fixture = stack();
    let allow = [SafeguardKind::Unreviewed, SafeguardKind::Unendorsed, SafeguardKind::ParentUnreviewed];
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &allow));
    expect![[r#"["child.txt", "mid.txt"]"#]].assert_eq(&left(&fixture, "mid"));
    expect![[r#"
        message "{\"action\":\"receive\",\"change\":\"child\",\"commit\":\"landed\"}\n"
        actions.jsonl "{\"action\":\"receive\",\"change\":\"child\",\"commit\":\"landed\"}\n"
        description.md ""
        format "v3"
    "#]]
    .assert_eq(&wrote(&fixture, "mid", &[("landed", fixture.tip("mid"))]));
    expect!["[]"].assert_eq(&left(&fixture, "child"));
}

#[test]
fn reviewed_change_carries_files_unreviewed_parent_had_not_left() {
    let fixture = stack();
    fixture.commit("child", &[("mid.txt", "mid, amended\n")]);
    review(&fixture, "child");
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[SafeguardKind::ParentUnreviewed]));
    expect![[r#"["mid.txt"]"#]].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn change_is_not_left_to_parent_reviewer_who_did_not_review_it() {
    let mut fixture = stack();
    fixture.cabaret.set_owners(&id("mid"), &[alice(), bob()].into(), &BTreeSet::new()).unwrap();
    review(&fixture, "mid");
    review(&fixture, "child");
    act_as(&mut fixture, &bob());
    review(&fixture, "mid");
    act_as(&mut fixture, &alice());
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[]));
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
    act_as(&mut fixture, &bob());
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn parent_reviewer_who_did_not_review_change_keeps_what_they_had_left() {
    let mut fixture = stack();
    fixture.cabaret.set_owners(&id("mid"), &[alice(), bob()].into(), &BTreeSet::new()).unwrap();
    review(&fixture, "child");
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[SafeguardKind::ParentUnreviewed]));
    act_as(&mut fixture, &bob());
    expect![[r#"["mid.txt"]"#]].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn review_by_obligation_parent_asks_only_once_change_lands_is_carried() {
    let mut fixture = Fixture::new();
    let obligations = "[[rule]]\nfiles = [\"child.txt\"]\nblock = \"bob@example.com\"\n";
    fixture.root("main", &[(".cabaret/obligations.toml", obligations)]);
    fixture.create("mid", "main", &alice());
    fixture.commit("mid", &[("mid.txt", "mid\n")]);
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    for change in ["mid", "child"] {
        review(&fixture, change);
        fixture.review_by_all(change);
    }
    act_as(&mut fixture, &bob());
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
    fixture.mark_all("child");
    act_as(&mut fixture, &alice());
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[]));
    act_as(&mut fixture, &bob());
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn review_by_obligation_is_carried() {
    let mut fixture = Fixture::new();
    let obligations = "[[rule]]\nfiles = [\"**\"]\nblock = \"bob@example.com\"\n";
    fixture.root("main", &[(".cabaret/obligations.toml", obligations)]);
    fixture.create("mid", "main", &alice());
    fixture.commit("mid", &[("mid.txt", "mid\n")]);
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    for change in ["mid", "child"] {
        review(&fixture, change);
        fixture.review_by_all(change);
    }
    act_as(&mut fixture, &bob());
    fixture.mark_all("mid");
    fixture.mark_all("child");
    act_as(&mut fixture, &alice());
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[]));
    act_as(&mut fixture, &bob());
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
}

const DATABASE_RULE: (&str, &str) =
    (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"db/**\"]\nblock = \"bob@example.com\"\n");

/// Alice reviews and endorses `change`, and bob reviews what it asks of him.
fn review_with_bob(fixture: &mut Fixture, change: &str) {
    review(fixture, change);
    fixture.review_by_all(change);
    act_as(fixture, &bob());
    fixture.mark_all(change);
    act_as(fixture, &alice());
}

#[test]
fn review_asked_by_rule_change_never_saw_is_left_in_parent() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[("db/schema.sql", "create\n")]);
    fixture.create("mid", "main", &alice());
    fixture.commit("mid", &[("mid.txt", "mid\n")]);
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[("db/schema.sql", "drop\n")]);
    review_with_bob(&mut fixture, "child");
    fixture.commit("mid", &[DATABASE_RULE]);
    review_with_bob(&mut fixture, "mid");
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[]));
    act_as(&mut fixture, &bob());
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn review_asked_by_rule_change_restores_is_left_in_parent() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[DATABASE_RULE, ("db/schema.sql", "create\n")]);
    fixture.create("mid", "main", &alice());
    fixture.commit("mid", &[(DATABASE_RULE.0, "")]);
    review_with_bob(&mut fixture, "mid");
    fixture.commit("mid", &[("db/schema.sql", "drop\n")]);
    review(&fixture, "mid");
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[DATABASE_RULE]);
    review_with_bob(&mut fixture, "child");
    let allow = [SafeguardKind::ParentUnreviewed];
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &allow));
    act_as(&mut fixture, &bob());
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn blocking_review_allowed_past_is_left_in_parent() {
    let mut fixture = Fixture::new();
    fixture.root("main", &[DATABASE_RULE, ("db/schema.sql", "create\n")]);
    fixture.create("mid", "main", &alice());
    fixture.commit("mid", &[("mid.txt", "mid\n")]);
    review(&fixture, "mid");
    fixture.review_by_all("mid");
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[("db/schema.sql", "drop\n")]);
    review(&fixture, "child");
    fixture.review_by_all("child");
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &[SafeguardKind::Unreviewed]));
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture, "mid", &[]));
    act_as(&mut fixture, &bob());
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&fixture, "mid"));
    expect!["[]"].assert_eq(&left(&fixture, "child"));
}

#[test]
fn nothing_is_carried_into_root() {
    let fixture = stack();
    let before = [("tip", fixture.tip("mid")), ("base", fixture.tip("main"))];
    assert!(!fixture.has_log("main"));
    expect!["landed into main"].assert_eq(&land(&fixture, "mid", &UNREVIEWED));
    expect![[r#"
        message "{\"action\":\"receive\",\"change\":\"mid\",\"commit\":\"landed\"}\n"
        actions.jsonl "{\"action\":\"receive\",\"change\":\"mid\",\"commit\":\"landed\"}\n"
        description.md ""
        format "v3"
    "#]]
    .assert_eq(&wrote(&fixture, "main", &[("landed", fixture.tip("main"))]));
    expect![[r#"
        message "{\"action\":\"land\",\"revision\":\"tip\",\"bases\":[\"base\"],\"commit\":\"landed\",\"into\":\"main\"}\n{\"action\":\"archive\",\"tip\":\"tip\"}\n"
        actions.jsonl "{\"action\":\"land\",\"revision\":\"tip\",\"bases\":[\"base\"],\"commit\":\"landed\",\"into\":\"main\"}\n{\"action\":\"archive\",\"tip\":\"tip\"}\n"
        description.md ""
        format "v3"
    "#]]
    .assert_eq(&wrote(&fixture, "mid", &[before[0], before[1], ("landed", fixture.tip("main"))]));
}

#[test]
fn dry_run_carries_nothing() {
    let fixture = stack();
    review(&fixture, "mid");
    review(&fixture, "child");
    let logs = || ["mid", "child"].map(|change| fixture.log_head(change));
    let before = logs();
    fixture.cabaret.land_dry_run(&id("child"), &BTreeSet::new()).unwrap();
    assert_eq!(logs(), before);
}

#[test]
fn review_left_at_land_stays_to_read_and_mark_however_parent_moves_on() {
    let fixture = stack();
    review(&fixture, "mid");
    fixture.commit("child", &[("mid.txt", "mid, amended\n")]);
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &UNREVIEWED));
    fixture.commit("mid", &[("child.txt", "child, amended\n"), ("later.txt", "later\n")]);
    expect![[r#"
        Added { path: "child.txt" }: absent -> "child\n"
        Modified { path: "mid.txt" }: "mid\n" -> "mid, amended\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "child", DiffView::Review, &[]));
    fixture.cabaret.mark(&id("child"), &["child.txt".parse().unwrap()], None).unwrap();
    expect![[r#"
        Modified { path: "mid.txt" }: "mid\n" -> "mid, amended\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "child", DiffView::Review, &[]));
    fixture.mark_all("child");
    expect!["[]"].assert_eq(&left(&fixture, "child"));
}

#[test]
fn change_landed_before_opening_to_all_still_asks_its_followers() {
    let mut fixture = Fixture::new();
    let obligations = "[[rule]]\nfiles = [\"**\"]\nfollow = \"bob@example.com\"\n";
    // Alice alone is too few owners for her endorsing to open it to all.
    fixture.root("main", &[PAIR, (".cabaret/obligations.toml", obligations)]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    review(&fixture, "child");
    act_as(&mut fixture, &bob());
    expect!["[]"].assert_eq(&left(&fixture, "child"));
    act_as(&mut fixture, &alice());
    expect!["landed into main"].assert_eq(&land(&fixture, "child", &[SafeguardKind::FewOwners]));
    act_as(&mut fixture, &bob());
    expect![[r#"["child.txt"]"#]].assert_eq(&left(&fixture, "child"));
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   child  1 file
    "#]]
    .assert_eq(&awaiting(&fixture, &bob()));
}

#[test]
fn follow_review_stays_due_after_land_until_done() {
    let mut fixture = Fixture::new();
    let obligations = "[[rule]]\nfiles = [\"**\"]\nfollow = \"bob@example.com\"\n";
    fixture.root("main", &[(".cabaret/obligations.toml", obligations)]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    review(&fixture, "child");
    fixture.review_by_all("child");
    expect!["landed into main"].assert_eq(&land(&fixture, "child", &[]));
    fixture.commit("main", &[("later.txt", "later\n")]);
    act_as(&mut fixture, &bob());
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   child  1 file
    "#]]
    .assert_eq(&awaiting(&fixture, &bob()));
    expect![[r#"
        Added { path: "child.txt" }: absent -> "child\n"
    "#]]
    .assert_eq(&view_diff(&fixture, "child", DiffView::Review, &[]));
    fixture.mark_all("child");
    expect![[r#"
        Inbox
        nothing waiting on bob@example.com
    "#]]
    .assert_eq(&awaiting(&fixture, &bob()));
    expect![[r#"
        Inbox
        nothing waiting on alice@example.com
    "#]]
    .assert_eq(&awaiting(&fixture, &alice()));
}

#[test]
fn change_archived_without_landing_awaits_no_review() {
    let fixture = stack();
    fixture.request_review("child");
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   mid      request review
          ╰─○   child  1 file
    "#]]
    .assert_eq(&awaiting(&fixture, &alice()));
    fixture.archive("child");
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   mid  request review
    "#]]
    .assert_eq(&awaiting(&fixture, &alice()));
    expect![[r#"["child.txt"]"#]].assert_eq(&left(&fixture, "child"));
}

#[test]
fn landed_change_reopened_is_measured_against_its_parent_again() {
    let fixture = stack();
    review(&fixture, "mid");
    let base = short(fixture.tip("mid"));
    expect!["landed into mid"].assert_eq(&land(&fixture, "child", &UNREVIEWED));
    expect![[r#"
        child
          parents mid
          owners alice@example.com
          archived
          title child
          base <mid then>
          diff +child.txt
    "#]]
    .assert_eq(&fixture.describe("child").replace(&base, "<mid then>"));
    fixture.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap();
    expect![[r#"
        child
          parents mid
          owners alice@example.com
          title child
          base child
          diff (empty)
    "#]]
    .assert_eq(&fixture.describe("child"));
}

/// Have the forge merge `child` into `mid` by a merge commit worded as the forge words one, as importing its forge
/// change's history then learns. Nothing here asked for the merge, as when a merge queue makes it or
/// someone does on the forge's own site. Returns that history.
fn merge_on_forge(fixture: &Fixture) -> PullRequest {
    let (onto, revision) = (fixture.tip("mid"), fixture.tip("child"));
    let commit = fixture.merge("mid", "child", &[]);
    let response = include_str!("../../../forge/tests/unit/github_responses/merged.json")
        .replace("\"baseRefName\": \"main\"", "\"baseRefName\": \"mid\"")
        .replace("land-merge", "child")
        .replace("ecff322c3282dac2510273c494688eb1aceda18a", &onto.to_string())
        .replace("578710b716c3a9700a1c9e7f5c185699015ea811", &revision.to_string())
        .replace("5ae78b878b3994d76a4b723f5894aefbd9f7b833", &commit.to_string());
    let pull_request = serde_json::from_str::<Response>(&response).unwrap().pull_request().unwrap();
    fixture.cabaret.import_pull_request(&pull_request, Some(onto)).unwrap();
    assert_eq!(fixture.snapshot("child").landed, Some(commit));
    pull_request
}

#[test]
fn change_merged_on_forge_is_reviewed_in_reviewed_parent() {
    let fixture = stack();
    review(&fixture, "mid");
    review(&fixture, "child");
    merge_on_forge(&fixture);
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn unreviewed_change_merged_on_forge_keeps_its_review_out_of_reviewed_parent() {
    let fixture = stack();
    review(&fixture, "mid");
    merge_on_forge(&fixture);
    expect!["[]"].assert_eq(&left(&fixture, "mid"));
    expect![[r#"["child.txt"]"#]].assert_eq(&left(&fixture, "child"));
}

#[test]
fn change_merged_on_forge_is_left_in_parent_with_review_left() {
    let fixture = stack();
    review(&fixture, "child");
    merge_on_forge(&fixture);
    expect![[r#"["mid.txt"]"#]].assert_eq(&left(&fixture, "mid"));
}

#[test]
fn merge_on_forge_imported_again_carries_no_more_review() {
    let fixture = stack();
    let pull_request = merge_on_forge(&fixture);
    let carried = (left(&fixture, "mid"), left(&fixture, "child"));
    expect![[r#"("[\"child.txt\", \"mid.txt\"]", "[]")"#]].assert_eq(&format!("{carried:?}"));
    fixture.cabaret.import_pull_request(&pull_request, Some(fixture.parents(fixture.tip("mid"))[0])).unwrap();
    assert_eq!(carried, (left(&fixture, "mid"), left(&fixture, "child")));
}

/// The lands `change`'s page lists.
fn landed(fixture: &Fixture, change: &str) -> String {
    let page = fixture.cabaret.show_text(&id(change)).unwrap().to_string();
    page.split_once("Landed:\n").map_or_else(String::new, |(_, landed)| landed.to_owned())
}

#[test]
fn change_merged_on_forge_is_listed_as_landed_in_its_parent() {
    let fixture = stack();
    merge_on_forge(&fixture);
    expect![[r#"
        child
    "#]]
    .assert_eq(&landed(&fixture, "mid"));
}

#[test]
fn permanent_change_merged_on_forge_stays_open() {
    let fixture = stack();
    fixture.cabaret.set_permanent(&id("child"), true, &BTreeSet::from([SafeguardKind::ImpermanentParents])).unwrap();
    merge_on_forge(&fixture);
    let child = fixture.snapshot("child");
    assert!(child.permanent && !child.archived);
}
