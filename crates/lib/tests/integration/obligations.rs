//! Review obligations: who the obligations files at a change's tip ask to review which of its
//! files, and what that holds up; `CODEOWNERS` too.

use std::collections::BTreeSet;

use cabaret_lib::{
    DiffView, Identity, Pathspec, Reviewing, Scope, Tag,
    log::{ForgeEvent, LogAction},
    safeguard::SafeguardKind,
};
use expect_test::expect;

use super::fixture::{Fixture, PLACE, alice, bob, carol, id, landed_into, outcome};

const STORAGE: (&str, &str) = (".cabaret/roles/storage", "bob@example.com\ncarol@example.com\n");

/// Trunk holds `governing`, and `child`, owned by alice, edits a schema, a guide and a source
/// file. Alice has reviewed and endorsed it, and it is up for review by all.
fn governed(governing: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", governing);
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
    let page = fixture.cabaret.show_text(&id("child")).unwrap().to_string();
    page.lines().find_map(|line| line.strip_prefix("Next step: ")).unwrap().to_owned()
}

/// The Review section of `viewer`'s home page.
fn awaiting(fixture: &Fixture, viewer: &Identity) -> String {
    let lines = fixture.cabaret.home_text(viewer).unwrap().lines;
    let lines = lines.iter().map(|line| line.segments.iter().map(|segment| segment.text.as_str()).collect::<String>());
    lines.take_while(|line| !line.is_empty()).map(|line| line + "\n").collect()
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
        ◌   main
        ╰─○   child  1 file
    "#]]
    .assert_eq(&awaiting(&fixture, &carol()));
    mark(&mut fixture, &bob(), "db/schema.sql");
    expect!["[]"].assert_eq(&left(&mut fixture, &carol()));
    expect![[r#"
        Inbox
        nothing waiting on carol@example.com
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
        nothing waiting on bob@example.com
    "#]]
    .assert_eq(&awaiting(&fixture, &bob()));
    expect!["[!v] request review"].assert_eq(&next_step(&fixture));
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
    let page = fixture.cabaret.show_text(&id("child")).unwrap().to_string();
    page[page.find("Next step: ").unwrap()..].to_owned()
}

/// How `viewer`'s home page draws `child` under each heading it appears beneath.
fn drawn(fixture: &Fixture, viewer: &Identity) -> String {
    let mut drawn = Vec::new();
    let mut heading = String::new();
    for line in fixture.cabaret.home_text(viewer).unwrap().lines {
        for segment in &line.segments {
            match segment.tag {
                Some(Tag::Heading) => heading.clone_from(&segment.text),
                Some(tag) if segment.text == "child" => drawn.push(format!("{heading}: {tag:?}\n")),
                _ => {}
            }
        }
    }
    drawn.concat()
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
        "not a member" is neither an email nor a role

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
fn broken_change_is_drawn_blocked_for_owner_and_kept_from_others() {
    let mut fixture = governed(&[UNKNOWN_ROLE]);
    expect![[r#"
        Inbox: Blocked
        Outbox: Blocked
    "#]]
    .assert_eq(&drawn(&fixture, &alice()));
    expect![""].assert_eq(&drawn(&fixture, &bob()));
    expect!["[]"].assert_eq(&left(&mut fixture, &bob()));
}

/// Trunk holds `governing`, and `child`, owned by alice, makes `edits` to it. Alice has reviewed
/// and endorsed it, and it is up for review by all.
fn altering(governing: &[(&str, &str)], edits: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", governing);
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
fn role_only_followed_asks_member_it_drops_to_follow() {
    let mut fixture = altering(&[STORAGE, (".cabaret/obligations.toml", SCHEMA_RULE)], &[LEAVING_STORAGE]);
    expect!["[]"].assert_eq(&left(&mut fixture, &bob()));
    expect![[r#"[".cabaret/roles/storage"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn role_blocking_far_from_changed_files_holds_land_for_member_it_drops() {
    let far = ("services/billing/.cabaret/obligations.toml", "[[rule]]\nfiles = [\"**\"]\nblock = \"storage\"\n");
    let mut fixture = altering(&[STORAGE, (".cabaret/obligations.toml", SCHEMA_RULE), far], &[LEAVING_STORAGE]);
    expect![[r#"[".cabaret/roles/storage"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["refused: files left to review by: carol@example.com"].assert_eq(&land(&fixture));
}

#[test]
fn role_blocking_only_at_base_holds_land_for_member_it_drops() {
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

fn github(login: &str) -> Identity { Identity::github(login) }

/// `reviewer` approving `child` on GitHub as it now is.
fn approve(fixture: &Fixture, reviewer: &Identity) {
    let actions = vec![LogAction::MarkAll { reviewer: reviewer.clone(), revision: fixture.tip("child") }];
    let event =
        ForgeEvent { id: "review-1".parse().unwrap(), place: PLACE, author: reviewer.clone(), time: 10, actions };
    fixture.cabaret.import_forge_events(&id("child"), &[event]).unwrap();
}

#[test]
fn code_owner_holds_land_until_one_approves() {
    let mut fixture = governed(&[("CODEOWNERS", "* @dave\n*.sql @bob @carol\n/docs/\n")]);
    expect![[r#"["db/schema.sql"]"#]].assert_eq(&left(&mut fixture, &github("bob")));
    expect![[r#"["src/main.rs"]"#]].assert_eq(&left(&mut fixture, &github("dave")));
    approve(&fixture, &github("bob"));
    expect!["refused: files left to review by: github:dave"].assert_eq(&land(&fixture));
}

#[test]
fn code_owners_add_to_obligations_that_do_not_inherit() {
    let fixture = governed(&[
        ("CODEOWNERS", "*.sql @carol\n"),
        (
            "db/.cabaret/obligations.toml",
            "inherit = false\n\n[[rule]]\nfiles = [\"*.sql\"]\nblock = \"bob@example.com\"\n",
        ),
    ]);
    expect!["refused: files left to review by: bob@example.com, github:carol"].assert_eq(&land(&fixture));
}

#[test]
fn only_first_code_owners_file_is_read() {
    let fixture =
        governed(&[("docs/CODEOWNERS", "* @dave\n"), ("CODEOWNERS", "* @carol\n"), (".github/CODEOWNERS", "* @bob\n")]);
    expect!["refused: files left to review by: github:bob"].assert_eq(&land(&fixture));
}

#[test]
fn code_owning_team_is_role_of_its_name() {
    let mut fixture = governed(&[STORAGE, ("CODEOWNERS", "*.sql @acme/storage\n")]);
    expect!["refused: files left to review by: bob@example.com, carol@example.com"].assert_eq(&land(&fixture));
    mark(&mut fixture, &bob(), "db/schema.sql");
    expect!["landed into main"].assert_eq(&land(&fixture));
}

#[test]
fn unreadable_code_owners_break_change() {
    for (code_owners, expected) in [
        (
            "*.sql @acme/storage\n",
            expect![[r#"
        Next step: fix obligations in CODEOWNERS

        CODEOWNERS:
        no role is named storage

        (no description)
    "#]],
        ),
        (
            "*.sql carol\n",
            expect![[r#"
        Next step: fix obligations in CODEOWNERS

        CODEOWNERS:
        line 1: "carol" is neither an account, a team nor an email

        (no description)
    "#]],
        ),
    ] {
        expected.assert_eq(&next_step_on(&governed(&[("CODEOWNERS", code_owners)])));
    }
}

#[test]
fn code_owners_edit_asks_owners_of_files_it_alters() {
    let mut fixture = altering(
        &[("CODEOWNERS", "* @alice\n/db/ @bob\n/docs/ @dave\n"), ("db/a.sql", ""), ("docs/a.md", ""), ("a.txt", "")],
        &[("CODEOWNERS", "* @alice\n/db/ @bob\n/docs/ @dave\n*.sql @carol\n")],
    );
    expect!["[]"].assert_eq(&left(&mut fixture, &github("dave")));
    expect!["refused: files left to review by: github:alice, github:bob, github:carol"].assert_eq(&land(&fixture));
}

#[test]
fn code_owners_file_taking_over_asks_owners_it_replaces() {
    let fixture = altering(&[("CODEOWNERS", "* @bob\n")], &[(".github/CODEOWNERS", "* @carol\n")]);
    expect!["refused: files left to review by: github:bob, github:carol"].assert_eq(&land(&fixture));
}

#[test]
fn role_of_code_owning_team_holds_land_for_member_it_drops() {
    let mut fixture = altering(&[STORAGE, ("CODEOWNERS", "*.sql @acme/storage\n")], &[LEAVING_STORAGE]);
    expect![[r#"[".cabaret/roles/storage"]"#]].assert_eq(&left(&mut fixture, &carol()));
    expect!["refused: files left to review by: carol@example.com"].assert_eq(&land(&fixture));
}
