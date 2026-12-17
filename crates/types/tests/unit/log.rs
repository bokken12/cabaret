//! How each format of log commit stores actions, which every log already written holds Cabaret to.

use std::{collections::BTreeSet, fmt::Write};

use cabaret_types::log::{self, Format, LogAction};
use expect_test::{Expect, expect};
use strum::VariantNames;

/// Every action as the first format stores it. Lines are only ever added, never edited: Cabaret
/// must read whatever it once wrote.
const V1: &str = r#"{"action":"add-owner","owner":"alice@example.com"}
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

/// Every action as the second format stores it.
const V2: &str = r#"{"action":"add-owner","owner":"alice@example.com"}
{"action":"add-parent","parent":"main"}
{"action":"endorse","endorser":"alice@example.com"}
{"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
{"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
{"action":"remove-owner","owner":"alice@example.com"}
{"action":"remove-parent","parent":"main"}
{"action":"set-archived","archived":true}
{"action":"set-archived","archived":false}
{"action":"set-description","description":"Greets the reader.\n"}
{"action":"set-description","description":null}
{"action":"set-permanent","permanent":true}
{"action":"set-permanent","permanent":false}
{"action":"set-reviewing","reviewing":"none"}
{"action":"set-reviewing","reviewing":"owners"}
{"action":"set-reviewing","reviewing":"all"}
{"action":"set-title","title":"Greet the reader"}
{"action":"set-title","title":null}
{"action":"unendorse","endorser":"alice@example.com"}
"#;

/// Every action as the third format stores it.
const V3: &str = r#"{"action":"add-owner","owner":"alice@example.com"}
{"action":"add-parent","parent":"main"}
{"action":"endorse","endorser":"alice@example.com"}
{"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
{"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
{"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
{"action":"remove-owner","owner":"alice@example.com"}
{"action":"remove-parent","parent":"main"}
{"action":"set-archived","archived":true}
{"action":"set-archived","archived":false}
{"action":"set-description","description":"Greets the reader.\n"}
{"action":"set-description","description":null}
{"action":"set-permanent","permanent":true}
{"action":"set-permanent","permanent":false}
{"action":"set-reviewing","reviewing":"none"}
{"action":"set-reviewing","reviewing":"owners"}
{"action":"set-reviewing","reviewing":"all"}
{"action":"set-title","title":"Greet the reader"}
{"action":"set-title","title":null}
{"action":"unendorse","endorser":"alice@example.com"}
"#;

/// Every action as the fourth format stores it.
const V4: &str = r#"{"action":"add-owner","owner":"alice@example.com"}
{"action":"add-parent","parent":"main"}
{"action":"dequeue","reason":"failed_checks"}
{"action":"dequeue","reason":null}
{"action":"endorse","endorser":"alice@example.com"}
{"action":"enqueue"}
{"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
{"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
{"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
{"action":"remove-owner","owner":"alice@example.com"}
{"action":"remove-parent","parent":"main"}
{"action":"set-archived","archived":true}
{"action":"set-archived","archived":false}
{"action":"set-description","description":"Greets the reader.\n"}
{"action":"set-description","description":null}
{"action":"set-permanent","permanent":true}
{"action":"set-permanent","permanent":false}
{"action":"set-reviewing","reviewing":"none"}
{"action":"set-reviewing","reviewing":"owners"}
{"action":"set-reviewing","reviewing":"all"}
{"action":"set-title","title":"Greet the reader"}
{"action":"set-title","title":null}
{"action":"unendorse","endorser":"alice@example.com"}
"#;

/// Every action as the fifth format stores it.
const V5: &str = r#"{"action":"add-owner","owner":"alice@example.com"}
{"action":"add-parent","parent":"main"}
{"action":"dequeue","reason":"failed_checks"}
{"action":"dequeue","reason":null}
{"action":"endorse","endorser":"alice@example.com"}
{"action":"enqueue"}
{"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
{"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
{"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
{"action":"receive","change":"child","commit":"76543210fedcba9876543210fedcba9876543210"}
{"action":"remove-owner","owner":"alice@example.com"}
{"action":"remove-parent","parent":"main"}
{"action":"set-archived","archived":true}
{"action":"set-archived","archived":false}
{"action":"set-description","description":"Greets the reader.\n"}
{"action":"set-description","description":null}
{"action":"set-permanent","permanent":true}
{"action":"set-permanent","permanent":false}
{"action":"set-reviewing","reviewing":"none"}
{"action":"set-reviewing","reviewing":"owners"}
{"action":"set-reviewing","reviewing":"all"}
{"action":"set-title","title":"Greet the reader"}
{"action":"set-title","title":null}
{"action":"unendorse","endorser":"alice@example.com"}
"#;

/// Every action as the sixth format stores it.
const V6: &str = r#"{"action":"add-owner","owner":"alice@example.com"}
{"action":"add-parent","parent":"main"}
{"action":"dequeue","reason":"failed_checks"}
{"action":"dequeue","reason":null}
{"action":"endorse","endorser":"alice@example.com"}
{"action":"enqueue"}
{"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
{"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
{"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
{"action":"mark-all","reviewer":"github:alice","revision":"0123456789abcdef0123456789abcdef01234567"}
{"action":"receive","change":"child","commit":"76543210fedcba9876543210fedcba9876543210"}
{"action":"remove-owner","owner":"alice@example.com"}
{"action":"remove-parent","parent":"main"}
{"action":"set-archived","archived":true}
{"action":"set-archived","archived":false}
{"action":"set-description","description":"Greets the reader.\n"}
{"action":"set-description","description":null}
{"action":"set-forge-author","author":"github:alice"}
{"action":"set-permanent","permanent":true}
{"action":"set-permanent","permanent":false}
{"action":"set-reviewing","reviewing":"none"}
{"action":"set-reviewing","reviewing":"owners"}
{"action":"set-reviewing","reviewing":"all"}
{"action":"set-title","title":"Greet the reader"}
{"action":"set-title","title":null}
{"action":"unendorse","endorser":"alice@example.com"}
"#;

/// Each line of `stored` over the action it is read as.
fn check(format: Format, stored: &str, expected: &Expect) {
    let mut out = String::new();
    for (line, action) in stored.lines().zip(log::parse(format, stored).unwrap()) {
        writeln!(out, "{line}\n  {action:?}").unwrap();
    }
    expected.assert_eq(&out);
}

#[test]
fn v1_actions_parse() {
    check(
        Format::V1,
        V1,
        &expect![[r#"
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
    "#]],
    );
}

#[test]
fn v2_actions_parse() {
    check(
        Format::V2,
        V2,
        &expect![[r#"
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
        {"action":"set-description","description":"Greets the reader.\n"}
          SetDescription { description: Some("Greets the reader.\n") }
        {"action":"set-description","description":null}
          SetDescription { description: None }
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
    "#]],
    );
}

#[test]
fn v3_actions_parse() {
    check(
        Format::V3,
        V3,
        &expect![[r#"
    {"action":"add-owner","owner":"alice@example.com"}
      AddOwner { owner: Identity("alice@example.com") }
    {"action":"add-parent","parent":"main"}
      AddParent { parent: "main" }
    {"action":"endorse","endorser":"alice@example.com"}
      Endorse { endorser: Identity("alice@example.com") }
    {"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
      Forget { reviewer: Identity("alice@example.com"), file: "src/greeting.txt" }
    {"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
      Land { revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)), bases: {RevisionId(Sha1(89abcdef0123456789abcdef0123456789abcdef)), RevisionId(Sha1(fedcba9876543210fedcba9876543210fedcba98))}, commit: RevisionId(Sha1(76543210fedcba9876543210fedcba9876543210)) }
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
    {"action":"set-description","description":"Greets the reader.\n"}
      SetDescription { description: Some("Greets the reader.\n") }
    {"action":"set-description","description":null}
      SetDescription { description: None }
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
"#]],
    );
}

#[test]
fn v4_actions_parse() {
    check(
        Format::V4,
        V4,
        &expect![[r#"
    {"action":"add-owner","owner":"alice@example.com"}
      AddOwner { owner: Identity("alice@example.com") }
    {"action":"add-parent","parent":"main"}
      AddParent { parent: "main" }
    {"action":"dequeue","reason":"failed_checks"}
      Dequeue { reason: Some("failed_checks") }
    {"action":"dequeue","reason":null}
      Dequeue { reason: None }
    {"action":"endorse","endorser":"alice@example.com"}
      Endorse { endorser: Identity("alice@example.com") }
    {"action":"enqueue"}
      Enqueue
    {"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
      Forget { reviewer: Identity("alice@example.com"), file: "src/greeting.txt" }
    {"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
      Land { revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)), bases: {RevisionId(Sha1(89abcdef0123456789abcdef0123456789abcdef)), RevisionId(Sha1(fedcba9876543210fedcba9876543210fedcba98))}, commit: RevisionId(Sha1(76543210fedcba9876543210fedcba9876543210)) }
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
    {"action":"set-description","description":"Greets the reader.\n"}
      SetDescription { description: Some("Greets the reader.\n") }
    {"action":"set-description","description":null}
      SetDescription { description: None }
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
"#]],
    );
}

#[test]
fn v5_actions_parse() {
    check(
        Format::V5,
        V5,
        &expect![[r#"
    {"action":"add-owner","owner":"alice@example.com"}
      AddOwner { owner: Identity("alice@example.com") }
    {"action":"add-parent","parent":"main"}
      AddParent { parent: "main" }
    {"action":"dequeue","reason":"failed_checks"}
      Dequeue { reason: Some("failed_checks") }
    {"action":"dequeue","reason":null}
      Dequeue { reason: None }
    {"action":"endorse","endorser":"alice@example.com"}
      Endorse { endorser: Identity("alice@example.com") }
    {"action":"enqueue"}
      Enqueue
    {"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
      Forget { reviewer: Identity("alice@example.com"), file: "src/greeting.txt" }
    {"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
      Land { revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)), bases: {RevisionId(Sha1(89abcdef0123456789abcdef0123456789abcdef)), RevisionId(Sha1(fedcba9876543210fedcba9876543210fedcba98))}, commit: RevisionId(Sha1(76543210fedcba9876543210fedcba9876543210)) }
    {"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
      Mark { reviewer: Identity("alice@example.com"), file: "src/greeting.txt", revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)) }
    {"action":"receive","change":"child","commit":"76543210fedcba9876543210fedcba9876543210"}
      Receive { change: "child", commit: RevisionId(Sha1(76543210fedcba9876543210fedcba9876543210)) }
    {"action":"remove-owner","owner":"alice@example.com"}
      RemoveOwner { owner: Identity("alice@example.com") }
    {"action":"remove-parent","parent":"main"}
      RemoveParent { parent: "main" }
    {"action":"set-archived","archived":true}
      SetArchived { archived: true }
    {"action":"set-archived","archived":false}
      SetArchived { archived: false }
    {"action":"set-description","description":"Greets the reader.\n"}
      SetDescription { description: Some("Greets the reader.\n") }
    {"action":"set-description","description":null}
      SetDescription { description: None }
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
"#]],
    );
}

#[test]
fn v6_actions_parse() {
    check(
        Format::V6,
        V6,
        &expect![[r#"
    {"action":"add-owner","owner":"alice@example.com"}
      AddOwner { owner: Identity("alice@example.com") }
    {"action":"add-parent","parent":"main"}
      AddParent { parent: "main" }
    {"action":"dequeue","reason":"failed_checks"}
      Dequeue { reason: Some("failed_checks") }
    {"action":"dequeue","reason":null}
      Dequeue { reason: None }
    {"action":"endorse","endorser":"alice@example.com"}
      Endorse { endorser: Identity("alice@example.com") }
    {"action":"enqueue"}
      Enqueue
    {"action":"forget","reviewer":"alice@example.com","file":"src/greeting.txt"}
      Forget { reviewer: Identity("alice@example.com"), file: "src/greeting.txt" }
    {"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":["89abcdef0123456789abcdef0123456789abcdef","fedcba9876543210fedcba9876543210fedcba98"],"commit":"76543210fedcba9876543210fedcba9876543210"}
      Land { revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)), bases: {RevisionId(Sha1(89abcdef0123456789abcdef0123456789abcdef)), RevisionId(Sha1(fedcba9876543210fedcba9876543210fedcba98))}, commit: RevisionId(Sha1(76543210fedcba9876543210fedcba9876543210)) }
    {"action":"mark","reviewer":"alice@example.com","file":"src/greeting.txt","revision":"0123456789abcdef0123456789abcdef01234567"}
      Mark { reviewer: Identity("alice@example.com"), file: "src/greeting.txt", revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)) }
    {"action":"mark-all","reviewer":"github:alice","revision":"0123456789abcdef0123456789abcdef01234567"}
      MarkAll { reviewer: Identity("github:alice"), revision: RevisionId(Sha1(0123456789abcdef0123456789abcdef01234567)) }
    {"action":"receive","change":"child","commit":"76543210fedcba9876543210fedcba9876543210"}
      Receive { change: "child", commit: RevisionId(Sha1(76543210fedcba9876543210fedcba9876543210)) }
    {"action":"remove-owner","owner":"alice@example.com"}
      RemoveOwner { owner: Identity("alice@example.com") }
    {"action":"remove-parent","parent":"main"}
      RemoveParent { parent: "main" }
    {"action":"set-archived","archived":true}
      SetArchived { archived: true }
    {"action":"set-archived","archived":false}
      SetArchived { archived: false }
    {"action":"set-description","description":"Greets the reader.\n"}
      SetDescription { description: Some("Greets the reader.\n") }
    {"action":"set-description","description":null}
      SetDescription { description: None }
    {"action":"set-forge-author","author":"github:alice"}
      SetForgeAuthor { author: Identity("github:alice") }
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
"#]],
    );
}

#[test]
fn v5_action_unknown_to_its_format_does_not_parse() {
    let stored =
        r#"{"action":"mark-all","reviewer":"github:alice","revision":"0123456789abcdef0123456789abcdef01234567"}"#;
    let error = log::parse(Format::V5, stored).unwrap_err();
    expect!["unknown variant `mark-all`, expected one of `add-owner`, `add-parent`, `dequeue`, `endorse`, `enqueue`, `forget`, `land`, `mark`, `receive`, `remove-owner`, `remove-parent`, `set-archived`, `set-description`, `set-permanent`, `set-reviewing`, `set-title`, `unendorse` at line 1 column 20"].assert_eq(&format!("{error:?}"));
}

#[test]
fn v4_action_unknown_to_its_format_does_not_parse() {
    let stored = r#"{"action":"receive","change":"child","commit":"76543210fedcba9876543210fedcba9876543210"}"#;
    let error = log::parse(Format::V4, stored).unwrap_err();
    expect!["unknown variant `receive`, expected one of `add-owner`, `add-parent`, `dequeue`, `endorse`, `enqueue`, `forget`, `land`, `mark`, `remove-owner`, `remove-parent`, `set-archived`, `set-description`, `set-permanent`, `set-reviewing`, `set-title`, `unendorse` at line 1 column 19"].assert_eq(&format!("{error:?}"));
}

#[test]
fn v3_action_unknown_to_its_format_does_not_parse() {
    let error = log::parse(Format::V3, r#"{"action":"enqueue"}"#).unwrap_err();
    expect!["unknown variant `enqueue`, expected one of `add-owner`, `add-parent`, `endorse`, `forget`, `land`, `mark`, `remove-owner`, `remove-parent`, `set-archived`, `set-description`, `set-permanent`, `set-reviewing`, `set-title`, `unendorse` at line 1 column 19"].assert_eq(&format!("{error:?}"));
}

#[test]
fn v2_action_unknown_to_its_format_does_not_parse() {
    let error = log::parse(Format::V2, V3.lines().find(|line| line.contains("land")).unwrap()).unwrap_err();
    expect!["unknown variant `land`, expected one of `add-owner`, `add-parent`, `endorse`, `forget`, `mark`, `remove-owner`, `remove-parent`, `set-archived`, `set-description`, `set-permanent`, `set-reviewing`, `set-title`, `unendorse` at line 1 column 16"].assert_eq(&format!("{error:?}"));
}

#[test]
fn land_without_bases_does_not_parse() {
    let stored = r#"{"action":"land","revision":"0123456789abcdef0123456789abcdef01234567","bases":[],"commit":"76543210fedcba9876543210fedcba9876543210"}"#;
    let error = log::parse(Format::V3, stored).unwrap_err();
    expect!["a land has bases"].assert_eq(&format!("{error:?}"));
}

#[test]
fn v1_action_unknown_to_its_format_does_not_parse() {
    let error = log::parse(Format::V1, r#"{"action":"set-description","description":null}"#).unwrap_err();
    expect!["unknown variant `set-description`, expected one of `add-owner`, `add-parent`, `endorse`, `forget`, `mark`, `remove-owner`, `remove-parent`, `set-archived`, `set-permanent`, `set-reviewing`, `set-title`, `unendorse` at line 1 column 27"].assert_eq(&format!("{error:?}"));
}

#[test]
fn formats_are_named_as_stored() {
    assert_eq!(Format::named(None), Some(Format::V1));
    assert_eq!(Format::named(Format::V2.name()), Some(Format::V2));
    assert_eq!(Format::named(Format::V3.name()), Some(Format::V3));
    assert_eq!(Format::named(Format::V4.name()), Some(Format::V4));
    assert_eq!(Format::named(Format::V5.name()), Some(Format::V5));
    assert_eq!(Format::named(Format::V6.name()), Some(Format::V6));
    assert_eq!(Format::named(Some("v7")), None);
    assert_eq!(log::LATEST, Format::V6);
}

#[test]
fn actions_render_as_latest_format_stores_them() {
    assert_eq!(log::render(&log::parse(Format::V6, V6).unwrap()).unwrap(), V6);
}

#[test]
fn every_action_is_among_those_latest_format_stores() {
    #[derive(serde::Deserialize)]
    struct Tagged {
        action: String,
    }
    let stored: BTreeSet<String> =
        V6.lines().map(|line| serde_json::from_str::<Tagged>(line).unwrap().action).collect();
    assert_eq!(stored, LogAction::VARIANTS.iter().map(|name| (*name).to_owned()).collect());
}

#[test]
fn action_with_unknown_field_does_not_parse() {
    let error = log::parse(Format::V1, r#"{"action":"add-owner","owner":"alice@example.com","since":10}"#).unwrap_err();
    expect!["unknown field `since`, expected `owner`"].assert_eq(&format!("{error:?}"));
}
