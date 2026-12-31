//! Review obligations: who the obligations files at a change's base and tip ask to review which
//! of its files, and what that holds up.

use std::collections::BTreeSet;

use cabaret_lib::{ChangeAt, DiffView, Identity, Pathspec, Reviewer, Reviewing, Scope, safeguard::SafeguardKind};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, carol, home_facts, id, landed_into, outcome};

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
    fixture.review_by_all("child");
    fixture
}

fn act_as(fixture: &mut Fixture, identity: &Identity) { fixture.cabaret.set_config(Scope::Local, identity).unwrap(); }

/// The files of `child` that `reviewer` has left to review.
fn left(fixture: &mut Fixture, reviewer: &Identity) -> String {
    act_as(fixture, reviewer);
    let files = fixture.cabaret.view_files(&id("child"), DiffView::Review, &[]).unwrap();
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
    outcome(fixture.cabaret.land(&id("child"), &BTreeSet::new()), |landing| {
        format!("landed into {}", landed_into(landing))
    })
}

fn next_step(fixture: &Fixture) -> String {
    let page = fixture.cabaret.show_text(&id("child")).unwrap();
    page.lines().find_map(|line| line.strip_prefix("Next step: ")).unwrap().to_owned()
}

/// The Review section of `viewer`'s home page.
fn awaiting(fixture: &Fixture, viewer: &Identity) -> String {
    let home = home_facts(&fixture.cabaret, viewer);
    home.lines().take_while(|line| !line.is_empty()).map(|line| line.to_owned() + "\n").collect()
}

#[test]
fn blocking_rule_refuses_land_until_member_marks() {
    let mut fixture =
        governed(&[STORAGE, (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n")]);
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
    expect![[r#"{"db/schema.sql"}"#]].assert_eq(&mark(&mut fixture, &bob(), "db/schema.sql"));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn one_of_role_drops_other_members_once_one_marks() {
    let mut fixture =
        governed(&[STORAGE, (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n")]);
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect![[r#"
        Inbox
        child on main: 1 to review · Shared
        main
    "#]]
    .assert_eq(&awaiting(&fixture, &carol()));
    mark(&mut fixture, &bob(), "db/schema.sql");
    expect!["[]"].assert_eq(&left(&mut fixture, &carol()));
    expect![[r#"
        Inbox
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
    expect!["refused: files left to review by: carol@example.com"].assert_eq(&land(&fixture));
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
        Inbox
    "#]]
    .assert_eq(&awaiting(&fixture, &bob()));
    expect!["request review"].assert_eq(&next_step(&fixture));
    fixture.review_by_all("child");
    expect!["review by bob@example.com"].assert_eq(&next_step(&fixture));
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture));
}

#[test]
fn directory_inherits_obligations_of_those_above() {
    let fixture = governed(&[
        (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n"),
        ("db/.cabaret/obligations.toml", "[[rule]]\nfiles = [\"*.sql\"]\nblock = \"carol@example.com\"\n"),
    ]);
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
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
    expect!["refused: files left to review by: carol@example.com"].assert_eq(&land(&fixture));
}

#[test]
fn obligations_are_read_from_tip_of_change() {
    let mut fixture = governed(&[]);
    fixture.commit(
        "child",
        &[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"src/**\"]\nblock = \"bob@example.com\"\n")],
    );
    fixture.mark_all("child");
    expect![[r#"["src/main.rs", ".cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture));
}

/// `child`'s page from its next step down.
fn next_step_on(fixture: &Fixture) -> String {
    let page = fixture.cabaret.show_text(&id("child")).unwrap();
    page[page.find("Next step: ").unwrap()..].to_owned()
}

const UNKNOWN_ROLE: (&str, &str) =
    (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n");

#[test]
fn malformed_obligations_file_breaks_change_naming_it() {
    let fixture = governed(&[("db/.cabaret/obligations.toml", "[[rule]]\nfiles = [\"*.sql\"]\n")]);
    expect!["refused: broken obligations in db/.cabaret/obligations.toml"].assert_eq(&land(&fixture));
    expect![[r#"
        Next step: fix obligations in db/.cabaret/obligations.toml

        db/.cabaret/obligations.toml:
        TOML parse error at line 1, column 1
          |
        1 | [[rule]]
          | ^^^^^^^^
        the rule for ["*.sql"] asks for no review

        (no description)
    "#]]
    .assert_eq(&next_step_on(&fixture));
}

#[test]
fn rule_naming_unknown_role_breaks_change_naming_its_file() {
    let fixture = governed(&[UNKNOWN_ROLE]);
    expect!["refused: broken obligations in .cabaret/obligations.toml"].assert_eq(&land(&fixture));
    expect![[r#"
        Next step: fix obligations in .cabaret/obligations.toml

        .cabaret/obligations.toml:
        no role is named storage

        (no description)
    "#]]
    .assert_eq(&next_step_on(&fixture));
}

#[test]
fn forge_account_is_obliged_like_anyone() {
    let rule = "[[rule]]\nfiles = [\"db/**\"]\nblock = \"github:dana | storage\"\n";
    let mut fixture = governed(&[STORAGE, (".cabaret/obligations.toml", rule)]);
    let dana = Identity("github:dana".to_owned());
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &dana));
    expect!["refused: files left to review by: bob@example.com, carol@example.com, github:dana"]
        .assert_eq(&land(&fixture));
    mark(&mut fixture, &dana, "db/schema.sql");
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn rule_asking_more_than_role_holds_breaks_change() {
    let fixture = governed(&[
        STORAGE,
        (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"3 of storage\"\n"),
    ]);
    expect!["fix obligations in .cabaret/obligations.toml"].assert_eq(&next_step(&fixture));
}

#[test]
fn malformed_role_file_breaks_change_naming_it() {
    let fixture = governed(&[(".cabaret/roles/storage", "not a member\n"), UNKNOWN_ROLE]);
    expect![[r#"
        Next step: fix obligations in .cabaret/roles/storage

        .cabaret/roles/storage:
        "not a member" is neither a person nor a role

        (no description)
    "#]]
    .assert_eq(&next_step_on(&fixture));
}

#[test]
fn role_including_itself_breaks_change_naming_roles_directory() {
    let fixture = governed(&[(".cabaret/roles/storage", "storage\n"), UNKNOWN_ROLE]);
    expect!["fix obligations in .cabaret/roles"].assert_eq(&next_step(&fixture));
}

#[test]
fn broken_change_lands_past_safeguard_asking_nobody() {
    let fixture = governed(&[UNKNOWN_ROLE]);
    let allow = BTreeSet::from([SafeguardKind::BrokenObligations]);
    expect!["main"].assert_eq(&landed_into(fixture.cabaret.land(&id("child"), &allow).unwrap()).to_string());
}

#[test]
fn owner_reviews_and_endorses_broken_change() {
    let mut fixture = governed(&[UNKNOWN_ROLE]);
    fixture.commit("child", &[("db/schema.sql", "create\nalter\n")]);
    expect![[r#"{"db/schema.sql"}"#]].assert_eq(&mark(&mut fixture, &alice(), "db/schema.sql"));
    fixture.endorse("child");
}

#[test]
fn broken_change_is_its_owners_to_fix_and_kept_from_others() {
    let mut fixture = governed(&[UNKNOWN_ROLE]);
    expect![[r#"
        Inbox
        child on main: fix obligations in .cabaret/obligations.toml · Broken
        main

        Outbox
        child on main: fix obligations in .cabaret/obligations.toml
        main

        Workspaces
        main: in main uncommitted
    "#]]
    .assert_eq(&home_facts(&fixture.cabaret, &alice()));
    expect![[r#"
        Inbox

        Outbox

        Workspaces
        main: in main uncommitted
    "#]]
    .assert_eq(&home_facts(&fixture.cabaret, &bob()));
    expect!["[]"].assert_eq(&left(&mut fixture, &bob()));
}

/// Trunk holds `governing`, and `child`, owned by alice, makes `edits` to it. Alice has reviewed
/// and endorsed it, and it is up for review by all.
fn altering(governing: &[(&str, &str)], edits: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", governing);
    fixture.create("child", "main", &alice());
    fixture.commit("child", edits);
    fixture.mark_all("child");
    fixture.endorse("child");
    fixture.review_by_all("child");
    fixture
}

const SCHEMA_RULE: &str = "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\nfollow = \"storage\"\n";

#[test]
fn obligations_file_governs_itself() {
    let rule = "[[rule]]\nfiles = [\"**\"]\nblock = \"bob@example.com\"\n";
    let mut fixture =
        altering(&[("db/.cabaret/obligations.toml", rule)], &[("db/.cabaret/obligations.toml", &format!("{rule}\n"))]);
    expect![[r#"["db/.cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture));
}

#[test]
fn removed_rule_asks_those_it_named_as_it_asked_them() {
    let mut fixture =
        altering(&[STORAGE, (".cabaret/obligations.toml", SCHEMA_RULE)], &[(".cabaret/obligations.toml", "")]);
    expect![[r#"[".cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect![[r#"[".cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture));
    expect![[r#"{".cabaret/obligations.toml"}"#]].assert_eq(&mark(&mut fixture, &bob(), ".cabaret/obligations.toml"));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn added_rule_asks_those_it_names() {
    let mut fixture = altering(&[STORAGE], &[(".cabaret/obligations.toml", SCHEMA_RULE)]);
    expect![[r#"[".cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect![[r#"[".cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &carol()));
}

#[test]
fn edit_leaving_rules_as_they_were_asks_nobody() {
    let mut fixture = altering(
        &[STORAGE, (".cabaret/obligations.toml", SCHEMA_RULE)],
        &[(".cabaret/obligations.toml", &format!("# who reviews schemas\n{SCHEMA_RULE}"))],
    );
    expect!["[]"].assert_eq(&left(&mut fixture, &bob()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

const LEAVING_STORAGE: (&str, &str) = (".cabaret/roles/storage", "bob@example.com\n");

#[test]
fn role_only_followed_asks_its_members_to_follow() {
    let mut fixture = altering(&[STORAGE, (".cabaret/obligations.toml", SCHEMA_RULE)], &[LEAVING_STORAGE]);
    expect![[r#"[".cabaret/roles/storage"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect![[r#"[".cabaret/roles/storage"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn role_blocking_far_from_changed_files_holds_land_for_its_members() {
    let far = ("services/billing/.cabaret/obligations.toml", "[[rule]]\nfiles = [\"**\"]\nblock = \"storage\"\n");
    let mut fixture = altering(&[STORAGE, (".cabaret/obligations.toml", SCHEMA_RULE), far], &[LEAVING_STORAGE]);
    expect![[r#"[".cabaret/roles/storage"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
}

#[test]
fn role_blocking_only_at_base_holds_land_for_its_members() {
    let rule = "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"storage\"\n";
    let mut fixture = altering(
        &[STORAGE, (".cabaret/obligations.toml", rule)],
        &[LEAVING_STORAGE, (".cabaret/obligations.toml", "")],
    );
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
    expect![[r#"[".cabaret/obligations.toml", ".cabaret/roles/storage"]"#]].assert_eq(&left(&mut fixture, &carol()));
}

#[test]
fn role_no_rule_asks_for_asks_nobody() {
    let mut fixture = altering(&[STORAGE], &[LEAVING_STORAGE]);
    expect!["[]"].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn ceasing_to_inherit_asks_those_named_above() {
    let above = "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n";
    let within = "[[rule]]\nfiles = [\"*.md\"]\nfollow = \"carol@example.com\"\n";
    let mut fixture = altering(
        &[(".cabaret/obligations.toml", above), ("db/.cabaret/obligations.toml", within)],
        &[("db/.cabaret/obligations.toml", &format!("inherit = false\n\n{within}"))],
    );
    expect![[r#"["db/.cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect!["[]"].assert_eq(&left(&mut fixture, &carol()));
}

/// Bob blocks what is under `db`.
const DATABASE_RULE: (&str, &str) =
    (".cabaret/obligations.toml", "[[rule]]\nfiles = [\"db/**\"]\nblock = \"bob@example.com\"\n");
const SCHEMA: &str = "create one\ncreate two\ncreate three\ncreate four\ncreate five\n";

/// As [`altering`], the edits first removing `gone`.
fn moving(governing: &[(&str, &str)], gone: &str, edits: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", governing);
    fixture.create("child", "main", &alice());
    fixture.remove("child", &[gone]);
    fixture.commit("child", edits);
    fixture.mark_all("child");
    fixture.endorse("child");
    fixture.review_by_all("child");
    fixture
}

#[test]
fn removed_rule_still_asks_for_files_it_named() {
    let mut fixture = altering(
        &[DATABASE_RULE, ("db/schema.sql", SCHEMA)],
        &[(DATABASE_RULE.0, ""), ("db/schema.sql", "drop\n"), ("db/new.sql", "new\n")],
    );
    expect![[r#"[".cabaret/obligations.toml", "db/new.sql", "db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &bob()));
}

#[test]
fn removed_follower_still_follows_files_changed_beside() {
    let rule = "[[rule]]\nfiles = [\"db/**\"]\nfollow = \"carol@example.com\"\n";
    let mut fixture = altering(
        &[(".cabaret/obligations.toml", rule), ("db/schema.sql", SCHEMA)],
        &[(".cabaret/obligations.toml", ""), ("db/schema.sql", "drop\n")],
    );
    expect![[r#"[".cabaret/obligations.toml", "db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn joining_role_does_not_meet_what_it_was_asked_before() {
    let rule = "[[rule]]\nfiles = [\"db/**\"]\nblock = \"storage\"\n";
    let mut fixture = altering(
        &[STORAGE, (".cabaret/obligations.toml", rule), ("db/schema.sql", SCHEMA)],
        &[(STORAGE.0, "alice@example.com\nbob@example.com\ncarol@example.com\n"), ("db/schema.sql", "drop\n")],
    );
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
    mark(&mut fixture, &bob(), "db/schema.sql");
    mark(&mut fixture, &bob(), STORAGE.0);
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn moved_file_asks_by_where_it_was() {
    let mut fixture =
        moving(&[DATABASE_RULE, ("db/schema.sql", SCHEMA)], "db/schema.sql", &[("src/schema.sql", SCHEMA)]);
    expect![[r#"["src/schema.sql"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture));
    expect![[r#"{"src/schema.sql"}"#]].assert_eq(&mark(&mut fixture, &bob(), "src/schema.sql"));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn obligations_file_moved_away_asks_those_it_named() {
    let rule = "[[rule]]\nfiles = [\"*.sql\"]\nblock = \"bob@example.com\"\n";
    let mut fixture =
        moving(&[("db/.cabaret/obligations.toml", rule)], "db/.cabaret/obligations.toml", &[("notes", rule)]);
    expect![[r#"["notes"]"#]].assert_eq(&left(&mut fixture, &bob()));
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture));
}

#[test]
fn obligations_unreadable_at_base_alone_break_nothing() {
    let fixture = altering(&[UNKNOWN_ROLE, ("db/schema.sql", SCHEMA)], &[STORAGE, ("db/schema.sql", "drop\n")]);
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
}

const STORAGE_BLOCKS: &str = "[[rule]]\nfiles = [\"db/**\"]\nblock = \"storage\"\n";

#[test]
fn removed_rule_is_met_by_as_many_as_it_asked_and_followed_by_the_rest() {
    let mut fixture =
        altering(&[STORAGE, (".cabaret/obligations.toml", STORAGE_BLOCKS)], &[(".cabaret/obligations.toml", "")]);
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
    mark(&mut fixture, &bob(), ".cabaret/obligations.toml");
    expect![[r#"[".cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn joining_role_is_reviewed_by_those_already_in_it() {
    let mut fixture = altering(
        &[STORAGE, (".cabaret/obligations.toml", STORAGE_BLOCKS)],
        &[(STORAGE.0, "alice@example.com\nbob@example.com\ncarol@example.com\n")],
    );
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
    mark(&mut fixture, &bob(), STORAGE.0);
    expect!["[]"].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn deleting_role_a_rule_elsewhere_asks_for_breaks_change() {
    let fixture = moving(&[STORAGE, ("services/.cabaret/obligations.toml", STORAGE_BLOCKS)], STORAGE.0, &[]);
    expect!["fix obligations in services/.cabaret/obligations.toml"].assert_eq(&next_step(&fixture));
}

#[test]
fn rule_added_for_unknown_role_breaks_change() {
    let fixture = altering(&[], &[(".cabaret/obligations.toml", STORAGE_BLOCKS)]);
    expect!["fix obligations in .cabaret/obligations.toml"].assert_eq(&next_step(&fixture));
}

#[test]
fn altering_whom_a_rule_asks_to_follow_leaves_whom_it_blocks_on() {
    let mut fixture = altering(
        &[STORAGE, (".cabaret/obligations.toml", SCHEMA_RULE)],
        &[(".cabaret/obligations.toml", "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n")],
    );
    expect![[r#"[".cabaret/obligations.toml"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

const SCHEMAS_BLOCKED: &str = "[[rule]]\nfiles = [\"**/*.sql\"]\nblock = \"bob@example.com\"\n";

#[test]
fn rule_parent_gained_since_refuses_land_until_rebased() {
    let fixture = governed(&[]);
    fixture.commit("main", &[(".cabaret/obligations.toml", SCHEMAS_BLOCKED)]);
    expect!["refused: main has since changed obligations in .cabaret/obligations.toml; rebase first"]
        .assert_eq(&land(&fixture));
    expect!["rebase onto main"].assert_eq(&next_step(&fixture));
    fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    expect!["refused: files left to review by: bob@example.com"].assert_eq(&land(&fixture));
}

#[test]
fn rule_parent_gained_elsewhere_lets_land() {
    let fixture = governed(&[]);
    fixture.commit("main", &[("services/.cabaret/obligations.toml", SCHEMAS_BLOCKED), ("later.txt", "later\n")]);
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn role_parent_deleted_since_refuses_land_of_rule_asking_for_it() {
    let follow = "[[rule]]\nfiles = [\"**\"]\nfollow = \"storage\"\n";
    let mut fixture = altering(&[STORAGE], &[(".cabaret/obligations.toml", follow)]);
    fixture.remove("main", &[STORAGE.0]);
    expect!["refused: main has since changed obligations in .cabaret/roles/storage; rebase first"]
        .assert_eq(&land(&fixture));
    fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    expect!["[]"].assert_eq(&left(&mut fixture, &bob()));
    expect!["refused: broken obligations in .cabaret/obligations.toml"].assert_eq(&land(&fixture));
}

#[test]
fn rule_parent_gained_since_refuses_land_of_role_it_may_ask_for() {
    let fixture = altering(&[STORAGE], &[LEAVING_STORAGE]);
    fixture.commit(
        "main",
        &[("services/.cabaret/obligations.toml", "[[rule]]\nfiles = [\"**\"]\nblock = \"2 of storage\"\n")],
    );
    expect!["refused: main has since changed obligations in services/.cabaret/obligations.toml; rebase first"]
        .assert_eq(&land(&fixture));
}

#[test]
fn reviewers_come_with_how_far_they_are() {
    let mut fixture = governed(&[(
        ".cabaret/obligations.toml",
        "[[rule]]\nfiles = [\"db/**\", \"docs/**\"]\nblock = \"bob@example.com & carol@example.com\"\n",
    )]);
    fixture.cabaret.add_owner(&id("child"), &"dana@example.com".parse().unwrap()).unwrap();
    let progress = |fixture: &Fixture| -> String {
        let id = id("child");
        let detail = fixture.cabaret.detail(ChangeAt { change: &id, land: None }).unwrap();
        let line = |Reviewer { who, owner, endorsed, files, left, blocks }: Reviewer| {
            format!("{who}: {left} of {files} left, owner: {owner}, endorsed: {endorsed}, blocks: {blocks}\n")
        };
        detail.reviewers.into_iter().map(line).collect()
    };
    expect![[r#"
        alice@example.com: 0 of 3 left, owner: true, endorsed: true, blocks: false
        dana@example.com: 3 of 3 left, owner: true, endorsed: false, blocks: true
        bob@example.com: 2 of 2 left, owner: false, endorsed: false, blocks: true
        carol@example.com: 2 of 2 left, owner: false, endorsed: false, blocks: true
    "#]]
    .assert_eq(&progress(&fixture));
    for (reviewer, file) in [(bob(), "db/schema.sql"), (carol(), "db/schema.sql"), (carol(), "docs/guide.md")] {
        assert!(!mark(&mut fixture, &reviewer, file).starts_with("error"));
    }
    expect![[r#"
        alice@example.com: 0 of 3 left, owner: true, endorsed: true, blocks: false
        dana@example.com: 3 of 3 left, owner: true, endorsed: false, blocks: true
        bob@example.com: 1 of 2 left, owner: false, endorsed: false, blocks: true
        carol@example.com: 0 of 2 left, owner: false, endorsed: false, blocks: false
    "#]]
    .assert_eq(&progress(&fixture));
}
