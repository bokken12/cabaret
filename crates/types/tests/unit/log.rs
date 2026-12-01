//! How log actions are stored, which every log already written holds Cabaret to.

use std::{collections::BTreeSet, fmt::Write};

use cabaret_types::log::{self, LogAction};
use expect_test::expect;
use strum::VariantNames;

/// Actions as logs hold them. Lines are only ever added, never edited: Cabaret must read
/// whatever it once wrote.
const STORED: &str = r#"{"action":"add-owner","owner":"alice@example.com"}
{"action":"add-parent","parent":"main"}
{"action":"endorse","endorser":"alice@example.com"}
{"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
{"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
{"action":"remove-owner","owner":"alice@example.com"}
{"action":"remove-parent","parent":"main"}
{"action":"set-archived","archived":true}
{"action":"set-archived","archived":false}
{"action":"set-permanent","permanent":true}
{"action":"set-permanent","permanent":false}
{"action":"set-reviewing","reviewing":"none"}
{"action":"set-reviewing","reviewing":"owners"}
{"action":"set-reviewing","reviewing":"all"}
{"action":"set-title","title":"Greet the reader"}
{"action":"set-title","title":null}
{"action":"unendorse","endorser":"alice@example.com"}
"#;

#[test]
fn stored_actions_parse() {
    let mut out = String::new();
    for (line, action) in STORED.lines().zip(log::parse(STORED).unwrap()) {
        writeln!(out, "{line}\n  {action:?}").unwrap();
    }
    expect![[r#"
        {"action":"add-owner","owner":"alice@example.com"}
          AddOwner { owner: Identity("alice@example.com") }
        {"action":"add-parent","parent":"main"}
          AddParent { parent: "main" }
        {"action":"endorse","endorser":"alice@example.com"}
          Endorse { endorser: Identity("alice@example.com") }
        {"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
          Forget { reviewer: Identity("alice@example.com"), file: "src/greeting.txt" }
        {"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
          Mark { reviewer: Identity("alice@example.com"), file: "src/greeting.txt", revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)) }
        {"action":"remove-owner","owner":"alice@example.com"}
          RemoveOwner { owner: Identity("alice@example.com") }
        {"action":"remove-parent","parent":"main"}
          RemoveParent { parent: "main" }
        {"action":"set-archived","archived":true}
          SetArchived { archived: true }
        {"action":"set-archived","archived":false}
          SetArchived { archived: false }
        {"action":"set-permanent","permanent":true}
          SetPermanent { permanent: true }
        {"action":"set-permanent","permanent":false}
          SetPermanent { permanent: false }
        {"action":"set-reviewing","reviewing":"none"}
          SetReviewing { reviewing: None }
        {"action":"set-reviewing","reviewing":"owners"}
          SetReviewing { reviewing: Owners }
        {"action":"set-reviewing","reviewing":"all"}
          SetReviewing { reviewing: All }
        {"action":"set-title","title":"Greet the reader"}
          SetTitle { title: Some("Greet the reader") }
        {"action":"set-title","title":null}
          SetTitle { title: None }
        {"action":"unendorse","endorser":"alice@example.com"}
          Unendorse { endorser: Identity("alice@example.com") }
    "#]].assert_eq(&out);
}

#[test]
fn actions_render_as_stored() {
    assert_eq!(log::render(&log::parse(STORED).unwrap()).unwrap(), STORED);
}

#[test]
fn every_action_is_among_stored() {
    #[derive(serde::Deserialize)]
    struct Tagged {
        action: String,
    }
    let stored: BTreeSet<String> =
        STORED.lines().map(|line| serde_json::from_str::<Tagged>(line).unwrap().action).collect();
    assert_eq!(stored, LogAction::VARIANTS.iter().map(|name| (*name).to_owned()).collect());
}

#[test]
fn action_with_unknown_field_does_not_parse() {
    let error = log::parse(r#"{"action":"add-owner","owner":"alice@example.com","since":10}"#).unwrap_err();
    expect!["unknown field `since`, expected `owner`"].assert_eq(&format!("{error:?}"));
}
