//! Telling a page that what it shows has changed.

use http::Method;

use super::{
    fixture::Fixture,
    site::{app, request, stack},
};

/// The version `body` is answered with by the call `name`.
fn version(fixture: &Fixture, name: &str, body: &str) -> String {
    let request = request(Method::POST, &format!("/api/{name}")).body(body.to_owned()).unwrap();
    let response = app(fixture).respond(&request);
    let (_, after) = response.body().split_once(r#""version":""#).expect("it says its version");
    after.split('"').next().unwrap().to_owned()
}

#[test]
fn a_version_moves_with_the_change_and_its_parents_alone() {
    let fixture = stack();
    let versions = || {
        [r#"{"change":"top"}"#, r#"{"change":"bottom"}"#, r#"{"change":"behind"}"#, r#"{"change":null}"#]
            .map(|body| version(&fixture, "latest", body))
    };
    let moved = |before: &[String; 4]| {
        let after = versions();
        [0, 1, 2, 3].map(|at| before[at] != after[at])
    };
    let before = versions();
    assert_eq!(moved(&before), [false; 4], "while nothing does");
    perform(&fixture, r#"{"kind":"setTitle","change":"top","title":"Renamed"}"#);
    assert_eq!(moved(&before), [true, false, false, true], "its child was renamed");
    let before = versions();
    perform(&fixture, r#"{"kind":"setTitle","change":"bottom","title":"Renamed"}"#);
    assert_eq!(moved(&before), [true, true, true, true], "the parent of both was");
}

#[test]
fn what_pages_show_says_the_version_it_was_read_at() {
    let fixture = stack();
    let every = version(&fixture, "latest", r#"{"change":null}"#);
    assert_eq!(version(&fixture, "concerns", "{}"), every);
    assert_eq!(version(&fixture, "changes", "{}"), every);
    let one = version(&fixture, "latest", r#"{"change":"top"}"#);
    assert_eq!(version(&fixture, "change", r#"{"change":"top","land":null}"#), one);
}

fn perform(fixture: &Fixture, action: &str) {
    let body = format!(r#"{{"action":{action},"allow":[]}}"#);
    let response = app(fixture).respond(&request(Method::POST, "/api/perform").body(body).unwrap());
    assert!(response.body().contains(r#""kind":"done""#), "{}", response.body());
}
