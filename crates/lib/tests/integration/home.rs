//! The home page: what each section includes for a viewer and how the page draws it.

use std::{collections::BTreeSet, fs};

use cabaret_lib::{HomeSection, Identity, Scope, Tag, Text};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, id};

/// Alice's home page as text, with what is tagged archived marked so, since text carries no tags.
fn home(fixture: &Fixture) -> String {
    let mut out = String::new();
    for line in fixture.cabaret.home_text(&alice()).unwrap().lines {
        for segment in line.segments {
            out.push_str(&segment.text);
            if segment.tag == Some(Tag::Archived) {
                out.push_str(" (archived)");
            }
        }
        out.push('\n');
    }
    out
}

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
        ◌   main
        ╰─◌   infra
          ╰─○   My feature  add code

        Outbox
        ◌   main
        ╰─◌   infra
          ╰─○   My feature  add code

        Workspaces
        ○   main  main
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
        ◌   main
        ╰─◌   base (archived)
          ├─○   left   fix parents
          ╰─○   right  fix parents

        Outbox
        ◌   main
        ╰─◌   base (archived)
          ├─○   left   fix parents
          ╰─○   right  fix parents

        Workspaces
        ○   main  main
    "#]]
    .assert_eq(&home(&fixture));
    let next_step = |change: &str| {
        let page = fixture.cabaret.show_text(&id(change)).unwrap().to_string();
        page.lines().find(|line| line.starts_with("Next step: ")).unwrap().to_owned()
    };
    expect!["Next step: [!pf] fix parents"].assert_eq(&next_step("left"));
    fixture.cabaret.fix_parents(&id("left"), &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        ◌   main
        ├─◌   base (archived)
        │ ╰─○   right  fix parents
        ╰─○   left     add code

        Outbox
        ◌   main
        ├─◌   base (archived)
        │ ╰─○   right  fix parents
        ╰─○   left     add code

        Workspaces
        ○   main  main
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
        ◌   main
        ╰─◌   infra
          ╰─○   feature  add code

        Outbox
        ◌   main
        ╰─◌   infra
          ╰─○   feature  add code

        Workspaces
        ◌   main
        ├─◌   infra
        │ ╰─○   feature  main-feature
        ╰─○   theirs     main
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
        ◌   main
        ╰─○   feature  add code

        Outbox
        ◌   main
        ╰─○   feature  add code

        Workspaces
        ○   main       main
        ╰─○   feature  main-feature missing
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
        ◌   main
        ╰─○   feature  add code

        Outbox
        ◌   main
        ╰─○   feature  add code

        Workspaces
        ○   main       main uncommitted
        ╰─○   feature  main-feature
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
        ◌   main
        ╰─◌   done (archived)
          ╰─○   after-done  fix parents

        Outbox
        ◌   main
        ╰─◌   done (archived)
          ╰─○   after-done  fix parents

        Workspaces
        ◌   main
        ╰─○   done (archived)          main
          ╰─○   after-done  main-after-done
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
        nothing waiting on alice@example.com

        Outbox
        alice@example.com is waiting on nothing

        Workspaces
        ○   main  main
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
        ◌   main
        ├─◌   infra
        │ ╰─○   feature  1 file · only you
        ╰─○   empty      add code

        Outbox
        ◌   main
        ├─○   empty      add code
        ╰─◌   infra
          ╰─○   feature  review by alice@example.com

        Workspaces
        ○   main  main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.mark_all("feature");
    expect![[r#"
        Inbox
        ◌   main
        ├─◌   infra
        │ ╰─○   feature  endorse · only you
        ╰─○   empty      add code

        Outbox
        ◌   main
        ├─○   empty      add code
        ╰─◌   infra
          ╰─○   feature  endorsement by alice@example.com

        Workspaces
        ○   main  main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.endorse("feature");
    expect![[r#"
        Inbox
        ◌   main
        ├─○   empty      add code
        ╰─◌   infra
          ╰─○   feature  add owners

        Outbox
        ◌   main
        ├─○   empty      add code
        ╰─◌   infra
          ╰─○   feature  add owners

        Workspaces
        ○   main  main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.cabaret.unendorse(&id("feature")).unwrap();
    fixture.commit("feature", &[("feature.txt", "feature 2\n")]);
    expect![[r#"
        Inbox
        ◌   main
        ├─◌   infra
        │ ╰─○   feature  1 file · only you
        ╰─○   empty      add code

        Outbox
        ◌   main
        ├─○   empty      add code
        ╰─◌   infra
          ╰─○   feature  review by alice@example.com

        Workspaces
        ○   main  main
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
        nothing waiting on alice@example.com

        Outbox
        ◌   main
        ╰─○   shared  review by bob@example.com

        Workspaces
        ○   main  main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("main", &[("main.txt", "main\n")]);
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   shared  rebase onto main

        Outbox
        ◌   main
        ╰─○   shared  rebase onto main

        Workspaces
        ○   main  main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
}

#[test]
fn change_leaves_the_inbox_of_an_owner_whose_crs_await_another() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("change", "main", &bob());
    fixture.cabaret.add_owner(&id("change"), &alice()).unwrap();
    fixture.commit("change", &[("file.txt", "CR(alice@example.com for bob@example.com): rename\n")]);
    fixture.request_review("change");
    fixture.mark_all("change");
    expect![[r#"
        Inbox
        nothing waiting on alice@example.com

        Outbox
        ◌   main
        ╰─○   change  CR fixes by bob@example.com · 1 CR

        Workspaces
        ○   main  main
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("change", &[("file.txt", "renamed\n")]);
    fixture.mark_all("change");
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   change  endorse

        Outbox
        ◌   main
        ╰─○   change  endorsement by alice@example.com, bob@example.com

        Workspaces
        ○   main  main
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
        ◌   main
        ├─○   mine    fix CRs
        ╰─○   theirs  fix CRs

        Outbox
        ◌   main
        ├─○   mine    CR fixes by alice@example.com, bob@example.com · 1 CR
        ╰─○   theirs  1 CR

        Workspaces
        ○   main  main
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
        ◌   main
        ├─○   everyone  1 file · only you
        ╰─○   draft     request review

        Outbox
        ◌   main
        ├─○   draft     request review
        ╰─○   everyone  review by alice@example.com

        Workspaces
        ○   main  main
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
        ◌   main
        ╰─○   feature  endorse · only you

        Outbox
        ◌   main
        ╰─○   feature  endorsement by alice@example.com

        Workspaces
        ○   main  main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    fixture.cabaret.rebase(&id("feature"), None, &BTreeSet::new()).unwrap();
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   feature  resolve conflicts in greeting.txt

        Outbox
        ◌   main
        ╰─○   feature  resolve conflicts in greeting.txt

        Workspaces
        ○   main  main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
    fixture.commit("feature", &[("greeting.txt", "hey there\n")]);
    expect![[r#"
        Inbox
        ◌   main
        ╰─○   feature  1 file · only you

        Outbox
        ◌   main
        ╰─○   feature  review by alice@example.com

        Workspaces
        ○   main  main uncommitted
    "#]]
    .assert_eq(&home(&fixture));
}

/// The more a change waiting on the viewer holds others up, the higher it comes.
#[test]
fn the_inbox_orders_changes_by_how_much_they_hold_others_up() {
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
    fixture.solo_root("main", &[(".cabaret/obligations.toml", obligations), ("greeting.txt", "hello\n")]);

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

    let home = fixture.cabaret.home(&alice()).unwrap();
    expect![[r#"
         ╭─────────┬──────────┬──────────────╮
         │ inbox 6 │ outbox 2 │ workspaces 1 │
        ─┘         └──────────┴──────────────┴─

        ◌   main
        ├─○   asked         1 file · 1 CR
        ├─○   conflicted    resolve conflicts in greeting.txt
        ├─○   sole          1 file · only you
        ├─○   shared        1 file
        ├─○   note-to-self  fix CRs
        ╰─○   follow        1 file · not blocking
    "#]]
    .assert_eq(&Text::home_section(&home, HomeSection::Inbox).unwrap().to_string());
}
