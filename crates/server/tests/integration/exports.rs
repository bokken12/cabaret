//! The page of what syncing has written to the forge.

use cabaret_lib::{Error, Exported, ForgeChange, ForgeChangeId, ForgeExport, ForgeState, ForgeWrite};
use cabaret_server::app::App;
use expect_test::expect;

use super::{
    fixture::{Fixture, alice, id},
    site::{app, get},
};

/// The page, with times dropped as they are of when the test runs.
fn page(app: &App) -> String {
    let line = |line: &str| match line.split_once("Z ") {
        Some((_, rest)) => format!("  <time> {rest}\n"),
        None => format!("{line}\n"),
    };
    get(app, "/exports").body().lines().map(line).collect()
}

#[test]
fn shows_pending_exports_over_past_ones() {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    let app = app(&fixture);
    expect![[r#"
        Synced: never

        Pending, if exporting:
          none

        Latest since the server started:
          none
    "#]]
    .assert_eq(&page(&app));

    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.cabaret.set_description(&id("child"), Some("Greets <less> formally.".into())).unwrap();
    fixture.request_review("child");
    let exports = fixture.cabaret.forge_exports().unwrap();
    let [open] = &exports[..] else { panic!("{exports:?}") };
    app.exports.record(&Exported { export: open, outcome: Ok(ForgeChangeId(1)) });
    let ForgeWrite::Open(fields) = &open.write else { panic!("{open:?}") };
    let was = ForgeChange {
        number: Some(ForgeChangeId(1)),
        title: Some("Was".into()),
        description: fields.description.clone(),
        parents: [id("other")].into(),
        state: ForgeState::Open,
    };
    let edit = ForgeExport { change: id("child"), write: ForgeWrite::Edit(was, fields.clone()) };
    let refusal = Error::from("GitHub said no");
    app.exports.record(&Exported { export: &edit, outcome: Err(&refusal) });
    expect![[r#"
        Synced: never

        Pending, if exporting:
          open for child, title "child", base "main", description "Greets <less> formally."

        Latest since the server started:
          <time> failed: GitHub said no: edit #1 for child, title "Was" -> "child", base "other" -> "main"
          <time> wrote #1: open for child, title "child", base "main", description "Greets <less> formally."
    "#]]
    .assert_eq(&page(&app));
}
