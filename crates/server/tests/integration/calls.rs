//! What the UI asks over HTTP.

use std::fmt::Write;

use cabaret_server::app::App;
use expect_test::{Expect, expect};
use http::{Method, StatusCode};

use super::pages::{app, request, stack};

fn call(app: &App, name: &str, body: &str) -> (StatusCode, String) {
    let request = request(Method::POST, &format!("/api/{name}")).body(body.to_owned()).unwrap();
    let response = app.respond(&request);
    (response.status(), response.into_body())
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
        {"viewer":"alice@example.com","synced":{"kind":"alone"},"trunk":"main","changes":[{"change":"behind","land":null,"title":"behind","archived":false,"owners":["alice@example.com","bob@example.com"],"parents":["bottom"],"task":{"what":{"kind":"nextStep"},"urgency":"chore"},"shepherding":{"nextStep":{"kind":"rebase","parents":["bottom"]}},"asking":0,"awaited":0,"workspace":null},
        {"change":"bottom","land":null,"title":"bottom","archived":false,"owners":["alice@example.com","bob@example.com"],"parents":["main"],"task":{"what":{"kind":"review","files":2},"urgency":"shared"},"shepherding":{"nextStep":{"kind":"review","reviewers":["alice@example.com","bob@example.com"]}},"asking":0,"awaited":0,"workspace":null},
        {"change":"main","land":null,"title":null,"archived":false,"owners":[],"parents":[],"task":null,"shepherding":null,"asking":0,"awaited":0,"workspace":null},
        {"change":"top","land":null,"title":"top","archived":false,"owners":["alice@example.com"],"parents":["bottom"],"task":{"what":{"kind":"nextStep"},"urgency":"chore"},"shepherding":{"nextStep":{"kind":"addCode"}},"asking":0,"awaited":0,"workspace":null}]}"#]].assert_eq(&body.replace("},{\"change\"", "},\n{\"change\""));
}

#[test]
fn a_change_comes_with_who_reviews_it() {
    let fixture = stack();
    let app = app(&fixture);
    let (_, body) = call(&app, "change", r#"{"change":"bottom","land":null}"#);
    let [tip, base] = [fixture.tip("bottom"), fixture.tip("main")].map(|revision| revision.to_string());
    expect![[r#"
        {"viewer":"alice@example.com",
        "synced":{"kind":"alone"},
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
        "bob@example.com"]},
        "yours":true,
        "behind":[],
        "leftLanded":[],
        "conflicts":[],
        "crs":[],
        "placement":null}}"#]]
    .assert_eq(&body.replace(&tip, "<tip>").replace(&base, "<base>").replace(",\"", ",\n\""));
    let (_, body) = call(&app, "files", r#"{"change":"bottom","land":null,"view":"review"}"#);
    expect![[r#"{"tip":"<tip>","files":[{"file":{"kind":"Modified","path":"greeting.txt"},"lines":{"kind":"text","added":1,"removed":0}},{"file":{"kind":"Added","path":"src/new.txt"},"lines":{"kind":"text","added":1,"removed":0}}]}"#]].assert_eq(&body.replace(&tip, "<tip>"));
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
        {"change":"behind","title":"behind","parents":["bottom"],"owners":["alice@example.com","bob@example.com"]}
        {"change":"bottom","title":"bottom","parents":["main"],"owners":["alice@example.com","bob@example.com"]}
        {"change":"main","title":null,"parents":[],"owners":[]}
        {"change":"top","title":"top","parents":["<id>"],"owners":["alice@example.com"]}"#]]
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
    expect!["403 that call was made from another site"].assert_eq(&format!(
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
