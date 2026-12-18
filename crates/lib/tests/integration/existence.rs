//! What is a change: a name with a tip, which is where its log says it was archived, or else its
//! branch, here or on origin as last fetched. A log with neither is kept and synced but names no
//! change, and names one again, as it was, once its branch is back. Nothing records either turn.

use std::collections::BTreeSet;

use cabaret_lib::{
    Identity,
    log::{ForgeEvent, LogAction},
    safeguard::SafeguardKind,
};
use expect_test::expect;
use nonempty_collections::nebts;

use super::fixture::{Fixture, alice, bob, id};

/// A bare origin holding `child` on `main`, and a repository on it that has synced once, as bob.
fn synced() -> (Fixture, Fixture) {
    let origin = Fixture::bare();
    origin.solo_root("main", &[("greeting.txt", "hello\n")]);
    origin.create("child", "main", &alice());
    let clone = Fixture::with_origin(&origin);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    (origin, clone)
}

fn home(fixture: &Fixture) -> String { fixture.cabaret.home_page(&alice()).unwrap().to_string() }

fn error<T>(attempt: cabaret_lib::Result<T>) -> String { format!("{:?}", attempt.map(drop).unwrap_err()) }

/// `change`'s log is kept, and names no change.
fn assert_orphaned(fixture: &Fixture, change: &str) {
    assert!(fixture.has_log(change));
    assert!(fixture.cabaret.orphans().unwrap().contains(&id(change)));
    assert!(!fixture.cabaret.changes().unwrap().contains(&id(change)));
    assert_eq!(error(fixture.cabaret.snapshot(&id(change))), format!("no change is named {change}"));
}

/// A push can take a log and refuse its branch.
#[test]
fn log_on_origin_without_its_branch_is_a_change_only_where_the_branch_is() {
    let (origin, author) = synced();
    author.create("local", "main", &bob());
    origin.protect("local");
    expect![[r#"
        {
            "local": "origin refused it: [remote rejected] (hook declined)",
        }
    "#]]
    .assert_debug_eq(&author.cabaret.sync().unwrap().apart);
    let other = Fixture::with_origin(&origin);
    assert!(other.cabaret.sync().unwrap().apart.is_empty());
    assert_eq!(author.snapshot("local").title.as_deref(), Some("local"));
    assert_orphaned(&other, "local");
    expect![[r#"
        Inbox
        ○   child  add code

        Outbox
        ○   child  add code

        Workspaces
        ○   main  main

        synced with origin just now
    "#]]
    .assert_eq(&home(&other));

    origin.unprotect();
    assert!(author.cabaret.sync().unwrap().apart.is_empty());
    assert!(other.cabaret.sync().unwrap().apart.is_empty());
    assert!(other.cabaret.orphans().unwrap().is_empty());
    assert_eq!(other.snapshot("local"), author.snapshot("local"));
}

#[test]
fn change_whose_branch_is_gone_everywhere_is_none_until_the_branch_is_back() {
    let (origin, clone) = synced();
    let tip = origin.commit("child", &[("child.txt", "child\n")]);
    origin.request_review("child");
    origin.mark_all("child");
    origin.endorse("child");
    origin.create("grandchild", "child", &alice());
    origin.commit("grandchild", &[("grandchild.txt", "grandchild\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    let before = clone.snapshot("child");
    expect![[r#"{Identity("alice@example.com"): {"child.txt": <tip>}}"#]]
        .assert_eq(&format!("{:?}", before.review).replace(&format!("{tip:?}"), "<tip>"));
    expect![[r#"{Identity("alice@example.com")}"#]].assert_eq(&format!("{:?}", before.endorsers));

    origin.delete_branch("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    // Nothing prunes what a fetch no longer finds.
    clone.forget_origin_branch("child");
    assert_orphaned(&origin, "child");
    assert_orphaned(&clone, "child");
    expect![[r#"
        Inbox
        ○   grandchild  fix parents

        Outbox
        ○   grandchild  fix parents

        Workspaces
        ○   main  main

        synced with origin just now
    "#]]
    .assert_eq(&home(&clone));

    let none = BTreeSet::new();
    for written in [
        clone.cabaret.mark(&id("child"), &[], None).map(drop),
        clone.cabaret.endorse(&id("child"), &none),
        clone.cabaret.set_title(&id("child"), Some("Retitled".into())),
        clone.cabaret.archive(&id("child"), &none),
    ] {
        expect!["no change is named child"].assert_eq(&error(written));
    }
    // Its log is of other commits than a change created under its name would have.
    expect!["child already exists"].assert_eq(&error(clone.cabaret.create(
        "child",
        &nebts![id("main")],
        &bob(),
        &none,
    )));

    // Measured against what its parent lands into, there being no tip of the parent's.
    assert_eq!(clone.snapshot("grandchild").bases, BTreeSet::from([clone.tip("main")]));
    expect![[r#"
        Some(
            FixParents,
        )
    "#]]
    .assert_debug_eq(&clone.cabaret.next_step(&id("grandchild")).unwrap());
    let allow = BTreeSet::from([SafeguardKind::NonOwner]);
    expect!["refused: its parents need fixing, to main"].assert_eq(&error(clone.cabaret.rebase(
        &id("grandchild"),
        None,
        &allow,
    )));

    origin.move_branch("child", tip);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    assert!(clone.cabaret.orphans().unwrap().is_empty());
    assert!(clone.cabaret.changes().unwrap().contains(&id("child")));
    assert_eq!(clone.snapshot("child"), before);
    expect![[r#"
        Some(
            RequestReview,
        )
    "#]]
    .assert_debug_eq(&clone.cabaret.next_step(&id("grandchild")).unwrap());
}

/// A forge deletes a merged head branch at once, and tells of the merge only when asked.
#[test]
fn change_whose_head_the_forge_deleted_is_archived_once_its_merge_is_imported() {
    let (origin, clone) = synced();
    let tip = origin.commit("child", &[("child.txt", "child\n")]);
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    origin.delete_branch("child");
    assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    // Nothing prunes what a fetch no longer finds.
    clone.forget_origin_branch("child");
    assert_orphaned(&clone, "child");

    let merged = ForgeEvent {
        id: "merged".parse().unwrap(),
        author: Identity("github:alice".into()),
        time: 20,
        actions: vec![LogAction::Archive { tip }],
    };
    clone.cabaret.import_forge_events(&id("child"), &[merged]).unwrap();
    assert!(clone.cabaret.orphans().unwrap().is_empty());
    let snapshot = clone.snapshot("child");
    assert!(snapshot.archived);
    assert_eq!(snapshot.tip, tip);
}

#[test]
fn fresh_clone_syncs_with_archived_orphaned_and_open_changes() {
    let origin = Fixture::bare();
    origin.solo_root("main", &[("greeting.txt", "hello\n")]);
    origin.create("done", "main", &alice());
    let done = origin.commit("done", &[("done.txt", "done\n")]);
    origin.archive("done");
    origin.delete_branch("done");
    origin.create("gone", "main", &alice());
    origin.create("on-gone", "gone", &alice());
    origin.delete_branch("gone");
    origin.create("open", "main", &alice());

    let clone = Fixture::with_origin(&origin);
    for _ in 0..2 {
        assert!(clone.cabaret.sync().unwrap().apart.is_empty());
    }
    // An archived change with no branch left is read by its name, and listed nowhere.
    expect![[r#"{"main", "on-gone", "open"}"#]].assert_eq(&format!("{:?}", clone.cabaret.changes().unwrap()));
    expect![[r#"{"gone"}"#]].assert_eq(&format!("{:?}", clone.cabaret.orphans().unwrap()));
    assert_eq!(clone.tip("done"), done);
    expect![[r#"
        Inbox
        ○   on-gone  fix parents
        ○   open     add code

        Outbox
        ○   on-gone  fix parents
        ○   open     add code

        Workspaces
        ○   main  main

        synced with origin just now
    "#]]
    .assert_eq(&home(&clone));
}

/// The first format's archive recorded no tip, so the change is at its branch or is none.
#[test]
fn archive_of_first_format_is_a_change_only_with_its_branch() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    let tip = fixture.commit("child", &[("child.txt", "child\n")]);
    let archived = fixture.first_format_commit(
        &[fixture.log_head("child")],
        10,
        "{\"action\":\"set-archived\",\"archived\":true}\n",
    );
    fixture.move_log("child", archived);
    assert!(fixture.snapshot("child").archived);
    assert_eq!(fixture.tip("child"), tip);

    fixture.delete_branch("child");
    assert_orphaned(&fixture, "child");

    fixture.move_branch("child", tip);
    assert!(fixture.snapshot("child").archived);
    assert!(fixture.cabaret.orphans().unwrap().is_empty());
}

#[test]
fn orphans_are_the_logs_that_name_no_change() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("plain", "main");
    for change in ["open", "archived", "branchless", "archived-branchless"] {
        fixture.create(change, "main", &alice());
    }
    fixture.archive("archived");
    fixture.archive("archived-branchless");
    fixture.delete_branch("archived-branchless");
    fixture.delete_branch("branchless");
    expect![[r#"{"branchless"}"#]].assert_eq(&format!("{:?}", fixture.cabaret.orphans().unwrap()));
    expect![[r#"{"archived", "main", "open", "plain"}"#]]
        .assert_eq(&format!("{:?}", fixture.cabaret.changes().unwrap()));
    assert!(fixture.snapshot("archived-branchless").archived);
    expect!["no change is named never"].assert_eq(&error(fixture.cabaret.snapshot(&id("never"))));
}
