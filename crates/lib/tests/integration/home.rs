//! The home page: what each section includes for a viewer, and what it says of each change.

use std::{collections::BTreeSet, fs};

use cabaret_lib::{Actor, Identity, Scope};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, home_facts, id};

fn home(fixture: &Fixture) -> String { home_facts(&fixture.cabaret, &alice()) }

#[test]
fn owned_changes_plus_open_ancestors_as_context() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("infra", "main", &bob());
    fixture.create("feature", "infra", &alice());
    fixture.create("unrelated", "main", &bob());
    fixture.cabaret.set_title(&id("feature"), Some("My feature".into()), &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        My feature on infra: add code · Chore
        infra on main
        main

        Outbox
        My feature on infra: add code
        infra on main
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

#[test]
fn archived_parent_stays_above_children_until_they_are_fixed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("base", "main", &alice());
    fixture.create("left", "base", &alice());
    fixture.create("right", "base", &alice());
    fixture.archive("base");
    expect![[r#"
        Inbox
        base (archived) on main
        left on base: fix parents · Chore
        main
        right on base: fix parents · Chore

        Outbox
        base (archived) on main
        left on base: fix parents
        main
        right on base: fix parents

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
    let next_step = |change: &str| {
        let page = fixture.cabaret.show_text(&id(change)).unwrap();
        page.lines().find(|line| line.starts_with("Next step: ")).unwrap().to_owned()
    };
    expect!["Next step: fix parents"].assert_eq(&next_step("left"));
    fixture.cabaret.fix_parents(&id("left"), &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        base (archived) on main
        left on main: add code · Chore
        main
        right on base: fix parents · Chore

        Outbox
        base (archived) on main
        left on main: add code
        main
        right on base: fix parents

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

#[test]
fn workspaces_section_shows_checked_out_changes_with_context() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("infra", "main", &bob());
    fixture.create("feature", "infra", &alice());
    fixture.create("theirs", "main", &bob());
    fixture.checkout("theirs");
    fixture.add_workspace("feature");
    expect![[r#"
        Inbox
        feature on infra: add code · Chore
        infra on main
        main

        Outbox
        feature on infra: add code
        infra on main
        main

        Workspaces
        feature on infra: in main-feature
        infra on main
        main
        theirs on main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

#[test]
fn workspace_with_deleted_directory_is_marked_missing() {
    let fixture = Fixture::new();
    fixture.root("main", &[("kept.txt", "kept\n")]);
    fixture.create("feature", "main", &alice());
    let workspace = fixture.add_workspace("feature");
    fixture.checkout("main");
    fs::remove_dir_all(workspace.workdir().unwrap()).unwrap();
    expect![[r#"
        Inbox
        feature on main: add code · Chore
        main

        Outbox
        feature on main: add code
        main

        Workspaces
        feature on main: in main-feature missing
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

#[test]
fn workspace_with_edited_file_is_marked_uncommitted() {
    let fixture = Fixture::new();
    fixture.root("main", &[("kept.txt", "kept\n")]);
    fixture.create("feature", "main", &alice());
    fixture.add_workspace("feature");
    fixture.checkout("main");
    fixture.write("kept.txt", "edited\n");
    expect![[r#"
        Inbox
        feature on main: add code · Chore
        main

        Outbox
        feature on main: add code
        main

        Workspaces
        feature on main: in main-feature
        main: in main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
}

/// An archived change hangs off what it landed into.
#[test]
fn workspaces_section_keeps_archived_changes() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("done", "main", &alice());
    fixture.create("after-done", "done", &alice());
    fixture.archive("done");
    fixture.checkout("done");
    fixture.add_workspace("after-done");
    expect![[r#"
        Inbox
        after-done on done: fix parents · Chore
        done (archived) on main
        main

        Outbox
        after-done on done: fix parents
        done (archived) on main
        main

        Workspaces
        after-done on done: in main-after-done
        done (archived) on main: in main
        main
    "#]]
    .assert_eq(&home(&fixture));
}

#[test]
fn nothing_owned_says_so() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("theirs", "main", &bob());
    expect![[r#"
        Inbox

        Outbox

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

/// Owners are to review every file of their changes, so one up for review whose files they have
/// not marked at the tip awaits them, and then awaits their endorsement; changes owned by others
/// do not, whatever their state.
#[test]
fn owned_changes_with_unmarked_files_await_review() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("infra", "main", &bob());
    fixture.commit("infra", &[("infra.txt", "infra\n")]);
    fixture.create("feature", "infra", &alice());
    fixture.commit("feature", &[("feature.txt", "feature\n")]);
    fixture.request_review("feature");
    fixture.create("empty", "main", &alice());
    expect![[r#"
        Inbox
        empty on main: add code · Chore
        feature on infra: 1 to review · Sole
        infra on main
        main

        Outbox
        empty on main: add code
        feature on infra: review by alice@example.com
        infra on main
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.mark_all("feature");
    expect![[r#"
        Inbox
        empty on main: add code · Chore
        feature on infra: endorse · Sole
        infra on main
        main

        Outbox
        empty on main: add code
        feature on infra: endorsement by alice@example.com
        infra on main
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.endorse("feature");
    expect![[r#"
        Inbox
        empty on main: add code · Chore
        feature on infra: land into infra · Chore
        infra on main
        main

        Outbox
        empty on main: add code
        feature on infra: land into infra
        infra on main
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.cabaret.unendorse(&id("feature")).unwrap();
    fixture.commit("feature", &[("feature.txt", "feature 2\n")]);
    expect![[r#"
        Inbox
        empty on main: add code · Chore
        feature on infra: 1 to review · Sole
        infra on main
        main

        Outbox
        empty on main: add code
        feature on infra: review by alice@example.com
        infra on main
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

/// A change of the viewer's whose next step is another's to take waits in the outbox alone, and
/// returns to the inbox once the step is theirs again.
#[test]
fn owned_changes_waiting_on_others_leave_the_inbox() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("shared", "main", &alice());
    fixture.cabaret.add_owner(&id("shared"), &bob()).unwrap();
    fixture.commit("shared", &[("shared.txt", "shared\n")]);
    fixture.request_review("shared");
    fixture.mark_all("shared");
    fixture.endorse("shared");
    expect![[r#"
        Inbox

        Outbox
        main
        shared on main: review by bob@example.com

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("main", &[("main.txt", "main\n")]);
    expect![[r#"
        Inbox

        Outbox
        main
        shared on main: review by bob@example.com

        Workspaces
        main: in main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
}

#[test]
fn change_whose_crs_await_another_leaves_the_inbox_of_an_owner_once_reviewed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("change", "main", &bob());
    fixture.cabaret.add_owner(&id("change"), &alice()).unwrap();
    fixture.commit("change", &[("file.txt", "CR(alice@example.com for bob@example.com): rename\n")]);
    fixture.request_review("change");
    expect![[r#"
        Inbox
        change on main: 1 to review · Shared
        main

        Outbox
        change on main: CR fixes by bob@example.com · CRs: 1
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.mark_all("change");
    expect![[r#"
        Inbox

        Outbox
        change on main: CR fixes by bob@example.com · CRs: 1
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("change", &[("file.txt", "renamed\n")]);
    fixture.mark_all("change");
    expect![[r#"
        Inbox
        change on main: endorse · Shared
        main

        Outbox
        change on main: review by bob@example.com and endorsement by alice@example.com
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

/// A `CR` a change adds brings it to the inbox of whoever it asks, and to the outbox of whoever
/// wrote it for another, whether or not they own the change; those put off for later do neither.
#[test]
fn added_crs_wait_on_whom_they_ask_for_whoever_wrote_them() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("theirs", "main", &bob());
    fixture.commit(
        "theirs",
        &[(
            "theirs.txt",
            "CR(bob for alice@example.com): check\nCR(alice@example.com): rename\nCR-soon(alice@example.com): later\n",
        )],
    );
    fixture.create("mine", "main", &alice());
    fixture.cabaret.add_owner(&id("mine"), &bob()).unwrap();
    fixture.commit("mine", &[("mine.txt", "CR: finish\nCR(alice@example.com for bob@example.com): look\n")]);
    fixture.request_review("mine");
    fixture.mark_all("mine");
    fixture.endorse("mine");
    expect![[r#"
        Inbox
        main
        mine on main: fix CRs · Asked
        theirs on main: fix CRs · Asked

        Outbox
        main
        mine on main: CR fixes by alice@example.com, bob@example.com · CRs: 1
        theirs on main: CRs: 1

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

/// Owners review a change only once it is up for review, by owners or by all.
#[test]
fn changes_await_review_only_once_up_for_it() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("draft", "main", &alice());
    fixture.commit("draft", &[("draft.txt", "draft\n")]);
    fixture.create("everyone", "main", &alice());
    fixture.commit("everyone", &[("everyone.txt", "everyone\n")]);
    fixture.review_by_all("everyone");
    expect![[r#"
        Inbox
        draft on main: request review · Chore
        everyone on main: 1 to review · Sole
        main

        Outbox
        draft on main: request review
        everyone on main: review by alice@example.com
        main

        Workspaces
        main: in main
    "#]]
    .assert_eq(&home(&fixture));
}

/// A rebase moves the tip to what the reviewed tip merged with the new base already is, conflict
/// included, so nothing new awaits review until that conflict is resolved.
#[test]
fn a_rebase_awaits_review_only_once_its_conflict_is_resolved() {
    let fixture = Fixture::new();
    fixture.root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("feature", "main", &alice());
    fixture.commit("feature", &[("greeting.txt", "hi\n")]);
    fixture.request_review("feature");
    fixture.mark_all("feature");
    fixture.commit("main", &[("main.txt", "main\n")]);
    fixture.cabaret.rebase(&id("feature"), None, &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        feature on main: endorse · Sole
        main

        Outbox
        feature on main: endorsement by alice@example.com
        main

        Workspaces
        main: in main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    fixture.cabaret.rebase(&id("feature"), None, &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        feature on main: resolve conflicts in greeting.txt · Broken
        main

        Outbox
        feature on main: resolve conflicts in greeting.txt
        main

        Workspaces
        main: in main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("feature", &[("greeting.txt", "hey there\n")]);
    expect![[r#"
        Inbox
        feature on main: 1 to review · Sole
        main

        Outbox
        feature on main: review by alice@example.com
        main

        Workspaces
        main: in main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
}

/// The more a change waiting on the viewer holds others up, the more urgent it is.
#[test]
fn the_inbox_says_how_urgent_each_change_is() {
    let act_as = |fixture: &mut Fixture, identity: &Identity| {
        fixture.cabaret.set_config(Scope::Local, identity).unwrap();
    };
    let mut fixture = Fixture::new();
    let obligations = r#"
[[rule]]
files = ["follow.txt"]
follow = "alice@example.com"

[[rule]]
files = ["shared.txt", "sole.txt", "asked.txt"]
block = "alice@example.com"

[[rule]]
files = ["shared.txt"]
block = "carol@example.com"
"#;
    fixture.root("main", &[(".cabaret/obligations.toml", obligations), ("greeting.txt", "hello\n")]);

    act_as(&mut fixture, &bob());
    for (change, content) in [
        ("follow", "follow\n"),
        ("shared", "shared\n"),
        ("sole", "sole\n"),
        ("asked", "CR(bob@example.com for alice@example.com): why?\n"),
    ] {
        fixture.create(change, "main", &bob());
        fixture.commit(change, &[(&format!("{change}.txt"), content)]);
        fixture.mark_all(change);
        fixture.endorse(change);
        fixture.review_by_all(change);
    }

    act_as(&mut fixture, &alice());
    fixture.create("note-to-self", "main", &alice());
    fixture.commit("note-to-self", &[("note.txt", "CR(alice@example.com): finish\n")]);
    fixture.create("conflicted", "main", &alice());
    fixture.commit("conflicted", &[("greeting.txt", "hi\n")]);
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    fixture.cabaret.rebase(&id("conflicted"), None, &BTreeSet::new()).unwrap();

    let home = home_facts(&fixture.cabaret, &alice());
    expect![[r#"
        Inbox
        asked on main: 1 to review · CRs: 1 · Asked
        conflicted on main: resolve conflicts in greeting.txt · Broken
        follow on main: 1 to review · CatchUp
        main
        note-to-self on main: fix CRs · Chore
        shared on main: 1 to review · Shared
        sole on main: 1 to review · Sole"#]]
    .assert_eq(home.split("\n\n").next().unwrap());
}

#[test]
fn each_viewer_is_told_what_they_endorsed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("shared", "main", &alice());
    fixture.cabaret.add_owner(&id("shared"), &bob()).unwrap();
    let endorsed = |viewer: Identity| {
        let concerns = fixture.cabaret.acting_as(Actor::Viewer(viewer)).concerns().unwrap();
        concerns
            .changes
            .into_iter()
            .filter(|concern| concern.endorsed)
            .map(|concern| concern.change)
            .collect::<Vec<_>>()
    };
    fixture.endorse("shared");
    assert_eq!(endorsed(alice()), [id("shared")]);
    assert_eq!(endorsed(bob()), []);
    fixture.cabaret.unendorse(&id("shared")).unwrap();
    assert_eq!(endorsed(alice()), []);
}
