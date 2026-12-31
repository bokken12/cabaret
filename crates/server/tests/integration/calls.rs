//! What the UI asks over HTTP.

use std::{fmt::Write, fs};

use cabaret_server::app::App;
use expect_test::{Expect, expect};
use http::{Method, StatusCode};

use super::{
    fixture::id,
    site::{app, request, stack, versionless},
};

fn call(app: &App, name: &str, body: &str) -> (StatusCode, String) {
    let request = request(Method::POST, &format!("/api/{name}")).body(body.to_owned()).unwrap();
    let response = app.respond(&request);
    (response.status(), versionless(response.body()))
}

fn check(app: &App, name: &str, body: &str, expected: &Expect) {
    let (status, body) = call(app, name, body);
    expected.assert_eq(&format!("{} {body}", status.as_u16()));
}

#[test]
fn concerns_come_with_their_ancestors() {
    let (status, body) = call(&app(&stack()), "concerns", "{}");
    assert_eq!(status, 200, "{body}");
    expect![[r#"
        {"viewer":"alice@example.com","version":"<version>","trunk":"main","changes":[{"change":"behind","land":null,"title":"behind","archived":false,"owners":["alice@example.com","bob@example.com"],"endorsed":true,"parents":["bottom"],"task":null,"shepherding":{"nextStep":{"kind":"review","reviewers":["bob@example.com"],"endorsers":[]}},"asking":0,"awaited":0,"workspace":null},
        {"change":"bottom","land":null,"title":"bottom","archived":false,"owners":["alice@example.com","bob@example.com"],"endorsed":false,"parents":["main"],"task":{"what":{"kind":"review","files":2},"urgency":"shared"},"shepherding":{"nextStep":{"kind":"review","reviewers":["alice@example.com","bob@example.com"],"endorsers":[]}},"asking":0,"awaited":0,"workspace":null},
        {"change":"main","land":null,"title":null,"archived":false,"owners":[],"endorsed":false,"parents":[],"task":null,"shepherding":null,"asking":0,"awaited":0,"workspace":null},
        {"change":"top","land":null,"title":"top","archived":false,"owners":["alice@example.com"],"endorsed":false,"parents":["bottom"],"task":{"what":{"kind":"nextStep"},"urgency":"chore"},"shepherding":{"nextStep":{"kind":"addCode"}},"asking":0,"awaited":0,"workspace":null}]}"#]].assert_eq(&body.replace("},{\"change\"", "},\n{\"change\""));
}

#[test]
fn a_change_comes_with_who_reviews_it() {
    let fixture = stack();
    let app = app(&fixture);
    let (_, body) = call(&app, "change", r#"{"change":"bottom","land":null}"#);
    let [tip, base] = [fixture.tip("bottom"), fixture.tip("main")].map(|revision| revision.to_string());
    expect![[r#"
        {"viewer":"alice@example.com",
        "version":"<version>",
        "trunk":"main",
        "change":"bottom",
        "land":null,
        "title":"bottom",
        "description":"Says <more>.",
        "archived":false,
        "landed":null,
        "permanent":false,
        "reviewing":"owners",
        "parents":[{"id":"main",
        "title":null}],
        "tip":"<tip>",
        "bases":["<base>"],
        "reviewers":[{"who":"alice@example.com",
        "owner":true,
        "endorsed":false,
        "files":2,
        "left":2,
        "blocks":true},{"who":"bob@example.com",
        "owner":true,
        "endorsed":false,
        "files":2,
        "left":2,
        "blocks":true}],
        "files":2,
        "left":2,
        "lands":{"latest":[],
        "earlier":false},
        "now":{"nextStep":{"kind":"review",
        "reviewers":["alice@example.com",
        "bob@example.com"],
        "endorsers":[]},
        "behind":[],
        "leftLanded":[],
        "conflicts":[],
        "crs":[],
        "placement":null}}"#]]
    .assert_eq(&body.replace(&tip, "<tip>").replace(&base, "<base>").replace(",\"", ",\n\""));
    let (_, body) = call(&app, "files", r#"{"change":"bottom","land":null,"view":"review"}"#);
    expect![[r#"{"tip":"<tip>","saved":null,"files":[{"file":{"kind":"Modified","path":"greeting.txt"},"lines":{"kind":"text","added":1,"removed":0}},{"file":{"kind":"Added","path":"src/new.txt"},"lines":{"kind":"text","added":1,"removed":0}}]}"#]].assert_eq(&body.replace(&tip, "<tip>"));
    check(&app, "people", "{}", &expect![[r#"200 ["alice@example.com","bob@example.com"]"#]]);
}

#[test]
fn safeguards_refuse_until_allowed() {
    let fixture = stack();
    let app = app(&fixture);
    let archive = |allow: &str| format!(r#"{{"action":{{"kind":"archive","change":"bottom"}},"allow":[{allow}]}}"#);
    check(
        &app,
        "perform",
        &archive(""),
        &expect![[
            r#"200 {"kind":"refused","safeguards":[{"kind":"open-children","children":[{"id":"behind","title":"behind"},{"id":"top","title":"top"}]}]}"#
        ]],
    );
    check(
        &app,
        "perform",
        &archive(r#""open-children""#),
        &expect![[r#"200 {"kind":"done","report":"archived “bottom”","created":null,"complete":true,"idle":null}"#]],
    );
}

#[test]
fn creates_changes_where_placed() {
    let fixture = stack();
    let app = app(&fixture);
    let create = |place: &str| format!(r#"{{"title":"New","place":{place},"allow":[]}}"#);
    check(
        &app,
        "create",
        &create(r#"{"kind":"childOf","parents":[]}"#),
        &expect!["400 Given collection was empty at line 1 column 54"],
    );
    let (_, made) = call(&app, "create", &create(r#"{"kind":"parentOf","child":"top"}"#));
    let id = made.split(r#""created":""#).nth(1).and_then(|rest| rest.split('"').next()).expect(&made);
    expect![[r#"{"kind":"done","report":"created “New”","created":"<id>","complete":true,"idle":null}"#]]
        .assert_eq(&made.replace(id, "<id>"));
    // By id, which is random for the new one.
    let (_, changes) = call(&app, "changes", "{}");
    let changes = changes.replace(id, "<id>").replace("},{", "}\n{");
    let mut changes: Vec<_> = changes.trim_matches(['[', ']']).lines().collect();
    changes.sort_unstable();
    expect![[r#"
        {"change":"<id>","title":"New","parents":["bottom"],"owners":["alice@example.com"]}
        {"change":"bottom","title":"bottom","parents":["main"],"owners":["alice@example.com","bob@example.com"]}
        {"change":"main","title":null,"parents":[],"owners":[]}
        {"change":"top","title":"top","parents":["<id>"],"owners":["alice@example.com"]}]}
        {"version":"<version>","open":[{"change":"behind","title":"behind","parents":["bottom"],"owners":["alice@example.com","bob@example.com"]}"#]]
    .assert_eq(&changes.join("\n"));
}

#[test]
fn what_the_ui_would_not_ask_is_malformed() {
    let app = app(&stack());
    check(&app, "nonsense", "{}", &expect!["400 nothing is called nonsense"]);
    check(
        &app,
        "concerns",
        r#"{"more":1}"#,
        &expect!["400 unknown field `more`, there are no fields at line 1 column 7"],
    );
    check(
        &app,
        "perform",
        r#"{"action":{"kind":"land","change":".."},"allow":[]}"#,
        &expect!["400 Reference name cannot contain repeated dots at line 1 column 39"],
    );
}

#[test]
fn other_sites_cannot_call() {
    let app = app(&stack());
    let elsewhere = request(Method::POST, "/api/concerns").header("sec-fetch-site", "cross-site");
    let response = app.respond(&elsewhere.body("{}".to_owned()).unwrap());
    expect!["403 that was posted from another site"].assert_eq(&format!(
        "{} {}",
        response.status().as_u16(),
        response.body()
    ));
}

#[test]
fn workspaces_of_the_server_are_nobodys_to_act_on() {
    let fixture = stack();
    let app = app(&fixture);
    let before = fixture.cabaret.workspaces().unwrap();
    let mut out = String::new();
    for action in [
        r#"{"kind":"commit","change":"bottom","paths":["greeting.txt"]}"#,
        r#"{"kind":"discard","change":"bottom","paths":["greeting.txt"]}"#,
        r#"{"kind":"addWorkspace","change":"bottom"}"#,
        r#"{"kind":"removeWorkspace","change":"bottom"}"#,
        r#"{"kind":"checkOut","change":"bottom"}"#,
    ] {
        let (status, body) = call(&app, "performHere", &format!(r#"{{"action":{action},"allow":[]}}"#));
        writeln!(out, "{} {body}", status.as_u16()).unwrap();
    }
    assert_eq!(fixture.cabaret.workspaces().unwrap(), before);
    expect![[r#"
        400 nothing is called performHere
        400 nothing is called performHere
        400 nothing is called performHere
        400 nothing is called performHere
        400 nothing is called performHere
    "#]]
    .assert_eq(&out);
}

/// So that what was written reaches others without waiting out the interval.
#[test]
fn only_what_writes_asks_for_a_sync() {
    let fixture = stack();
    let (schedule, woken) = cabaret_server::sync::Schedule::new();
    let app = App { schedule: std::sync::Arc::new(schedule), ..app(&fixture) };
    let asks = |name: &str, body: &str| {
        assert_eq!(call(&app, name, body).0, 200);
        woken.try_recv().is_ok()
    };
    assert!(!asks("concerns", "{}"));
    assert!(!asks("perform", r#"{"action":{"kind":"archive","change":"bottom"},"allow":[]}"#));
    assert!(asks("perform", r#"{"action":{"kind":"setTitle","change":"bottom","title":"Bottom"},"allow":[]}"#));
}

/// Commits arriving since are left to review.
#[test]
fn marking_reaches_only_what_the_reader_was_shown() {
    let fixture = stack();
    let app = app(&fixture);
    let shown = fixture.tip("bottom").to_string();
    fixture.commit("bottom", &[("greeting.txt", "hello again\n")]);
    let paths = r#"["greeting.txt","src/new.txt"]"#;
    let mark = format!(
        r#"{{"action":{{"kind":"mark","change":"bottom","land":null,"tip":"{shown}","paths":{paths}}},"allow":[]}}"#
    );
    assert_eq!(call(&app, "perform", &mark).0, 200);
    let (_, left) = call(&app, "files", r#"{"change":"bottom","land":null,"view":"review"}"#);
    assert!(left.contains("greeting.txt") && !left.contains("src/new.txt"), "{left}");
}

/// With thousands of changes, a page of one that read the others would be slow, so one it has no
/// need of is made unreadable.
#[test]
fn what_a_change_is_reads_no_unrelated_change() {
    let fixture = stack();
    let app = app(&fixture);
    fs::write(fixture.path("main/.git/refs/cabaret/changes/behind"), "1".repeat(40)).unwrap();
    let statuses = [
        ("change", r#"{"change":"top","land":null}"#),
        ("files", r#"{"change":"top","land":null,"view":"review"}"#),
        ("diff", r#"{"change":"bottom","land":null,"view":"diff","paths":["greeting.txt"]}"#),
        ("changes", "{}"),
        ("concerns", "{}"),
    ]
    .map(|(name, body)| format!("{} {name}", call(&app, name, body).0.as_u16()));
    expect![[r#"
        200 change
        200 files
        200 diff
        500 changes
        500 concerns"#]]
    .assert_eq(&statuses.join("\n"));
}

#[test]
fn viewing_as_someone_else_shows_what_they_see_and_changes_nothing() {
    let fixture = stack();
    let app = app(&fixture);
    let as_viewer = |viewer: &str, name: &str, body: &str| {
        let request = request(Method::POST, &format!("/api/{name}")).header("Cabaret-Viewer", viewer);
        let response = app.respond(&request.body(body.to_owned()).unwrap());
        format!("{} {}\n", response.status().as_u16(), response.body())
    };
    let concerns = as_viewer("bob%40example.com", "concerns", "{}");
    assert!(concerns.contains(r#""viewer":"bob@example.com""#), "{concerns}");
    let title = fixture.cabaret.title(&id("bottom")).unwrap();
    let set = r#"{"action":{"kind":"setTitle","change":"bottom","title":"Bob's"},"allow":[]}"#;
    expect![[r#"
        500 nothing can be changed while viewing as bob@example.com
        400 nobody goes by that to view as
    "#]]
    .assert_eq(&[as_viewer("bob%40example.com", "perform", set), as_viewer("%3Cbob", "concerns", "{}")].concat());
    assert_eq!(fixture.cabaret.title(&id("bottom")).unwrap(), title);
}

#[test]
fn only_someone_who_could_be_is_made_an_owner() {
    let fixture = stack();
    let app = app(&fixture);
    let add = |owner: &str| {
        let action = format!(r#"{{"action":{{"kind":"addOwner","change":"bottom","owner":"{owner}"}},"allow":[]}}"#);
        call(&app, "perform", &action).0.as_u16()
    };
    assert_eq!(["", "Carol <carol@example.com>", "carol@example.com"].map(add), [400, 400, 200]);
}
