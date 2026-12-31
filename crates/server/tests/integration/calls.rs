//! What the UI asks over HTTP.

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
        &expect![[r#"200 {"kind":"done","report":"archived “bottom”","created":null,"complete":true}"#]],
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
    expect![[r#"{"kind":"done","report":"created “New”","created":"<id>","complete":true}"#]]
        .assert_eq(&made.replace(id, "<id>"));
    // By id, which is random for the new one.
    let (_, changes) = call(&app, "changes", "{}");
    let changes = changes.replace(id, "<id>").replace("},{", "}\n{");
    let mut changes: Vec<_> = changes.trim_matches(['[', ']']).lines().collect();
    changes.sort_unstable();
    expect![[r#"
        {"change":"<id>","title":"New","parents":["bottom"]}
        {"change":"behind","title":"behind","parents":["bottom"]}
        {"change":"bottom","title":"bottom","parents":["main"]}
        {"change":"main","title":null,"parents":[]}
        {"change":"top","title":"top","parents":["<id>"]}"#]]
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
