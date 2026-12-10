//! Review obligations: who the obligations files at a change's tip ask to review which of its
//! files, and what that holds up.

use std::collections::BTreeSet;

use cabaret_lib::{Error, Identity, Pathspec, Reviewing, Scope};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, carol, id};

const STORAGE: (&str, &str) = (".cabaret/roles/storage", "bob@example.com\ncarol@example.com\n");

/// Trunk holds `governing`, and `child`, owned by alice, edits a schema, a guide and a source
/// file. Alice has reviewed and endorsed it, and it is up for review by all.
fn governed(governing: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", governing);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("db/schema.sql", "create\n"), ("docs/guide.md", "guide\n"), ("src/main.rs", "main\n")]);
    fixture.mark_all("child");
    fixture.endorse("child");
    fixture.cabaret.set_reviewing(&id("child"), Reviewing::All, &BTreeSet::new()).unwrap();
    fixture
}

fn act_as(fixture: &mut Fixture, identity: &Identity) { fixture.cabaret.set_config(Scope::Local, identity).unwrap(); }

/// The files of `child` that `reviewer` has left to review.
fn left(fixture: &mut Fixture, reviewer: &Identity) -> String {
    act_as(fixture, reviewer);
    let files = fixture.cabaret.review_files(&id("child"), &[]).unwrap();
    act_as(fixture, &alice());
    format!("{:?}", files.iter().map(|file| file.path().to_string()).collect::<Vec<_>>())
}

fn mark(fixture: &mut Fixture, reviewer: &Identity, file: &str) -> String {
    act_as(fixture, reviewer);
    let marked = fixture.cabaret.mark(&id("child"), &[file.parse::<Pathspec>().unwrap()], None);
    act_as(fixture, &alice());
    match marked {
        Ok(files) => format!("{files:?}"),
        Err(error) => format!("error: {error:?}"),
    }
}

fn land(fixture: &Fixture) -> String {
    match fixture.cabaret.land(&id("child"), &BTreeSet::new()) {
        Ok(parent) => format!("landed into {parent}"),
        Err(Error::Refused(refused)) => {
            format!("refused: {}", refused.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))
        }
        Err(error) => format!("error: {error:?}"),
    }
}

fn next_step(fixture: &Fixture) -> String {
    let page = fixture.cabaret.show_page(&id("child")).unwrap().to_string();
    page.lines().find_map(|line| line.strip_prefix("Next step: ")).unwrap().to_owned()
}

/// The Review section of `viewer`'s home page.
fn awaiting(fixture: &Fixture, viewer: &Identity) -> String {
    let lines = fixture.cabaret.home_page(viewer).unwrap().lines;
    let lines = lines.iter().map(|line| line.segments.iter().map(|segment| segment.text.as_str()).collect::<String>());
    lines.take_while(|line| !line.is_empty()).map(|line| line + "\n").collect()
}

#[test]
fn blocking_rule_refuses_land_until_member_marks() {
    let mut fixture =
        governed(&[STORAGE, (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n")]);
    expect!["refused: not all review obligations have been fulfilled (remaining: bob@example.com, carol@example.com)"]
        .assert_eq(&land(&fixture));
    expect![[r#"{"db/schema.sql"}"#]].assert_eq(&mark(&mut fixture, &bob(), "db/schema.sql"));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn one_of_role_drops_other_members_once_one_marks() {
    let mut fixture =
        governed(&[STORAGE, (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n")]);
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect![[r#"
        Review
        ○   child
    "#]]
    .assert_eq(&awaiting(&fixture, &carol()));
    mark(&mut fixture, &bob(), "db/schema.sql");
    expect!["[]"].assert_eq(&left(&mut fixture, &carol()));
    expect![[r#"
        Review
        nothing awaiting review by carol@example.com
    "#]]
    .assert_eq(&awaiting(&fixture, &carol()));
}

#[test]
fn two_of_role_keeps_asking_other_member() {
    let mut fixture = governed(&[
        STORAGE,
        (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"2 of storage\"\n"),
    ]);
    mark(&mut fixture, &bob(), "db/schema.sql");
    expect!["[]"].assert_eq(&left(&mut fixture, &bob()));
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["refused: not all review obligations have been fulfilled (remaining: carol@example.com)"]
        .assert_eq(&land(&fixture));
}

#[test]
fn follow_rule_asks_without_refusing_land() {
    let mut fixture =
        governed(&[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"docs/**\"]\nfollow = \"carol@example.com\"\n")]);
    expect![[r#"["docs/guide.md"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn obliged_reviewer_offered_only_files_asked_of_them() {
    let mut fixture =
        governed(&[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n")]);
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect!["error: nothing left to review or marked before in child matches 'src/main.rs'"].assert_eq(&mark(
        &mut fixture,
        &bob(),
        "src/main.rs",
    ));
    expect!["[]"].assert_eq(&left(&mut fixture, &carol()));
}

#[test]
fn change_not_up_for_review_by_all_asks_nobody_obliged() {
    let mut fixture =
        governed(&[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n")]);
    fixture.cabaret.set_reviewing(&id("child"), Reviewing::Owners, &BTreeSet::new()).unwrap();
    expect!["[]"].assert_eq(&left(&mut fixture, &bob()));
    expect![[r#"
        Review
        nothing awaiting review by bob@example.com
    "#]]
    .assert_eq(&awaiting(&fixture, &bob()));
    expect!["request review"].assert_eq(&next_step(&fixture));
    fixture.cabaret.set_reviewing(&id("child"), Reviewing::All, &BTreeSet::new()).unwrap();
    expect!["review by bob@example.com"].assert_eq(&next_step(&fixture));
    expect!["refused: not all review obligations have been fulfilled (remaining: bob@example.com)"]
        .assert_eq(&land(&fixture));
}

#[test]
fn directory_inherits_obligations_of_those_above() {
    let fixture = governed(&[
        (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n"),
        ("db/.cabaret/obligations.toml", "[[rule]]\nfiles = [\"*.sql\"]\nblock = \"carol@example.com\"\n"),
    ]);
    expect!["refused: not all review obligations have been fulfilled (remaining: bob@example.com, carol@example.com)"]
        .assert_eq(&land(&fixture));
}

#[test]
fn directory_not_inheriting_leaves_out_obligations_above() {
    let fixture = governed(&[
        (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n"),
        (
            "db/.cabaret/obligations.toml",
            "inherit = false\n\n[[rule]]\nfiles = [\"*.sql\"]\nblock = \"carol@example.com\"\n",
        ),
    ]);
    expect!["refused: not all review obligations have been fulfilled (remaining: carol@example.com)"]
        .assert_eq(&land(&fixture));
}

#[test]
fn obligations_are_read_from_tip_of_change() {
    let mut fixture = governed(&[]);
    fixture.commit(
        "child",
        &[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"src/**\"]\nblock = \"bob@example.com\"\n")],
    );
    fixture.mark_all("child");
    expect![[r#"["src/main.rs"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect!["refused: not all review obligations have been fulfilled (remaining: bob@example.com)"]
        .assert_eq(&land(&fixture));
}

#[test]
fn malformed_obligations_file_fails_naming_it() {
    let fixture = governed(&[("db/.cabaret/obligations.toml", "[[rule]]\nfiles = [\"*.sql\"]\n")]);
    expect![[r#"
        error: db/.cabaret/obligations.toml: TOML parse error at line 1, column 1
          |
        1 | [[rule]]
          | ^^^^^^^^
        the rule for ["*.sql"] asks for no review
    "#]]
    .assert_eq(&land(&fixture));
}

#[test]
fn rule_naming_unknown_role_fails_naming_its_file() {
    let fixture = governed(&[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n")]);
    expect!["error: .cabaret/obligations.toml: no role is named storage"].assert_eq(&land(&fixture));
}

#[test]
fn malformed_role_file_fails_naming_it() {
    let fixture = governed(&[
        (".cabaret/roles/storage", "not a member\n"),
        (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n"),
    ]);
    expect![[r#"error: .cabaret/roles/storage: "not a member" is neither an email nor a role"#]]
        .assert_eq(&land(&fixture));
}
