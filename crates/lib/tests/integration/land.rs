//! Landing: the parent merges the change in and the change is archived.

use std::collections::BTreeSet;

use cabaret_lib::{
    Identity, Reviewing, RevisionId,
    log::{ForgeEvent, LogAction},
    safeguard::{Safeguard, SafeguardKind},
};
use expect_test::expect;
use nonempty_collections::{NEBTreeSet, nebts};

use super::fixture::{Fixture, PLACE, alice, bob, id, landed_into, outcome, short, short_id};

fn shown(safeguards: impl IntoIterator<Item = Safeguard>) -> String {
    let shown: Vec<String> = safeguards.into_iter().map(|safeguard| safeguard.to_string()).collect();
    shown.join("; ")
}

/// `child` and its parent `main` have each committed since `child` forked, and its owner alice
/// has reviewed it.
fn diverged() -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("shared.txt", "shared\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.mark_all("child");
    fixture.endorse("child");
    fixture.commit("main", &[("main.txt", "main\n")]);
    fixture
}

fn land(fixture: &Fixture, change: &str) -> String { land_allowing(fixture, change, &BTreeSet::new()) }

fn land_allowing(fixture: &Fixture, change: &str, allow: &BTreeSet<SafeguardKind>) -> String {
    outcome(fixture.cabaret.land(&id(change), allow), |landing| format!("landed into {}", landed_into(landing)))
}

#[test]
fn change_merged_into_parent_and_archived() {
    let fixture = diverged();
    fixture.checkout("main");
    let fork = short(fixture.cabaret.base(&id("child")).unwrap());
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
    expect![[r#"
        main
          workspace main
          base main
          diff (empty)
    "#]]
    .assert_eq(&fixture.describe("main"));
    expect![[r#"
        child
          parents main
          owners alice@example.com
          endorsers alice@example.com
          archived
          reviewing all
          title child
          base <fork>
          diff +child.txt
    "#]]
    .assert_eq(&fixture.describe("child").replace(&fork, "<fork>"));
    expect![[r#"
        clean
        .cabaret/config.toml "minimum-owners = 1\n"
        child.txt "child\n"
        main.txt "main\n"
        shared.txt "shared\n"
    "#]]
    .assert_eq(&fixture.worktree());
}

/// The first parent of `change`'s tip, the others, and its message.
fn tip_commit(fixture: &Fixture, change: &str, names: &[(&str, RevisionId)]) -> String {
    let tip = fixture.tip(change);
    let name =
        |parent: &RevisionId| names.iter().find(|(_, revision)| revision == parent).map_or("?", |(name, _)| name);
    let parents: Vec<&str> = fixture.parents(tip).iter().map(name).collect();
    format!("parents {}\n{}", parents.join(" "), fixture.message(tip))
}

#[test]
fn change_level_with_parent_lands_as_commit_of_its_own() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("shared.txt", "shared\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.cabaret.set_title(&id("child"), Some("Add child file".into()), &BTreeSet::new()).unwrap();
    fixture.cabaret.set_description(&id("child"), Some("So that there is one.\n".into())).unwrap();
    fixture.mark_all("child");
    fixture.endorse("child");
    let names = [("main", fixture.tip("main")), ("child", fixture.tip("child"))];
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
    expect![[r#"
        parents main child
        Add child file

        So that there is one.

        Change: child
    "#]]
    .assert_eq(&tip_commit(&fixture, "main", &names));
}

#[test]
fn land_recorded_in_log_of_landed_change() {
    let fixture = diverged();
    let names = [("fork", fixture.snapshot("child").bases), ("child", [fixture.tip("child")].into())];
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
    let landed = fixture.snapshot("child").landed;
    assert_eq!(landed, Some(fixture.tip("main")));
    let mut log = fixture.metadata("child").replace(&landed.unwrap().to_string(), "<landed>");
    for (name, revisions) in names {
        let [revision] = revisions.into_iter().collect::<Vec<_>>().try_into().unwrap();
        log = log.replace(&revision.to_string(), &format!("<{name}>"));
    }
    expect![[r#"
        message "{\"action\":\"land\",\"revision\":\"<child>\",\"bases\":[\"<fork>\"],\"commit\":\"<landed>\",\"into\":\"main\"}\n{\"action\":\"archive\",\"tip\":\"<child>\"}\n"
        actions.jsonl "{\"action\":\"land\",\"revision\":\"<child>\",\"bases\":[\"<fork>\"],\"commit\":\"<landed>\",\"into\":\"main\"}\n{\"action\":\"archive\",\"tip\":\"<child>\"}\n"
        description.md ""
        format "v3"
    "#]].assert_eq(&log);
}

#[test]
fn landed_commit_outlasts_unarchiving() {
    let fixture = diverged();
    land(&fixture, "child");
    fixture.cabaret.unarchive(&id("child"), &BTreeSet::new()).unwrap();
    assert_eq!(fixture.snapshot("child").landed, Some(fixture.tip("main")));
}

#[test]
fn untitled_change_lands_under_its_id() {
    let fixture = diverged();
    fixture.cabaret.set_title(&id("child"), None, &BTreeSet::new()).unwrap();
    let names = [("main", fixture.tip("main")), ("child", fixture.tip("child"))];
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
    expect![[r#"
        parents main child
        child

        Change: child
    "#]]
    .assert_eq(&tip_commit(&fixture, "main", &names));
}

#[test]
fn dry_run_answers_as_landing_would_and_lands_nothing() {
    let fixture = diverged();
    let dry_run =
        |allow: &[SafeguardKind]| match fixture.cabaret.land_dry_run(&id("child"), &allow.iter().copied().collect()) {
            Ok(parent) => format!("can land into {parent}"),
            Err(error) => format!("{error:?}"),
        };
    let ready = fixture.state();
    expect!["can land into main"].assert_eq(&dry_run(&[]));
    assert_eq!(fixture.state(), ready);
    fixture.commit("child", &[("later.txt", "later\n")]);
    fixture.cabaret.set_owners(&id("child"), &[alice(), bob()].into(), &BTreeSet::new()).unwrap();
    let unready = fixture.state();
    expect![
        "refused: files left to review by: alice@example.com, bob@example.com; owners not yet endorsed: bob@example.com"
    ]
    .assert_eq(&dry_run(&[]));
    expect!["refused: owners not yet endorsed: bob@example.com"].assert_eq(&dry_run(&[SafeguardKind::Unreviewed]));
    expect!["can land into main"].assert_eq(&dry_run(&[SafeguardKind::Unreviewed, SafeguardKind::Unendorsed]));
    assert_eq!(fixture.state(), unready);
}

#[test]
fn conflicts_into_root_refuse() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    let tip = fixture.tip("main");
    let allow = BTreeSet::from([SafeguardKind::Conflicted, SafeguardKind::Unreviewed]);
    expect!["error: child would land conflicts in main, a root; rebase and resolve first"]
        .assert_eq(&land_allowing(&fixture, "child", &allow));
    assert_eq!(fixture.tip("main"), tip);
    assert!(!fixture.snapshot("child").archived);
}

/// `child` conflicts with its parent `mid`, which sits on `main`.
fn conflicting() -> Fixture {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("mid", "main", &alice());
    fixture.create("child", "mid", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.commit("mid", &[("greeting.txt", "hey\n")]);
    fixture.mark_all("mid");
    fixture.mark_all("child");
    fixture.endorse("child");
    fixture
}

#[test]
fn conflicts_refuse_unless_allowed() {
    let fixture = conflicting();
    expect!["refused: conflicts in greeting.txt"].assert_eq(&land(&fixture, "child"));
    expect!["landed into mid"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::Conflicted]),
    ));
    expect!["Next step: resolve conflicts in greeting.txt"].assert_eq(
        fixture
            .cabaret
            .show_text(&id("mid"))
            .unwrap()
            .to_string()
            .lines()
            .find(|line| line.starts_with("Next step"))
            .unwrap(),
    );
}

#[test]
fn conflicts_committed_by_rebase_refuse_fast_forward() {
    let fixture = conflicting();
    fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    fixture.mark_all("child");
    let tip = fixture.tip("mid");
    expect!["refused: conflicts in greeting.txt"].assert_eq(&land(&fixture, "child"));
    assert_eq!(fixture.tip("mid"), tip);
}

#[test]
fn conflicts_committed_by_rebase_into_root_refuse() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("greeting.txt", "hello\n")]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("greeting.txt", "hi\n")]);
    fixture.commit("main", &[("greeting.txt", "hey\n")]);
    fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    let tip = fixture.tip("main");
    let allow = BTreeSet::from([SafeguardKind::Conflicted, SafeguardKind::Unreviewed, SafeguardKind::Unendorsed]);
    expect!["error: child would land conflicts in main, a root; rebase and resolve first"]
        .assert_eq(&land_allowing(&fixture, "child", &allow));
    assert_eq!(fixture.tip("main"), tip);
}

#[test]
fn change_adding_nothing_is_error() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("empty", "main", &alice());
    fixture.endorse("empty");
    expect!["error: empty adds nothing to main; archive it instead"].assert_eq(&land(&fixture, "empty"));
    assert!(!fixture.snapshot("empty").archived);
}

#[test]
fn unreviewed_parent_refuses_unless_allowed() {
    let fixture = conflicting();
    fixture.commit("mid", &[("greeting.txt", "hi\n")]);
    fixture.cabaret.rebase(&id("child"), None, &BTreeSet::new()).unwrap();
    expect!["refused: files of “mid” left to review by: alice@example.com"].assert_eq(&land(&fixture, "child"));
    expect!["landed into mid"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::ParentUnreviewed]),
    ));
}

#[test]
fn uncommitted_refuses_unless_allowed() {
    let fixture = diverged();
    fixture.checkout("child");
    fixture.write("draft.txt", "draft\n");
    expect!["refused: workspace main has uncommitted changes"].assert_eq(&land(&fixture, "child"));
    expect!["landed into main"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::Uncommitted]),
    ));
}

#[test]
fn permanent_change_stays_open() {
    let fixture = diverged();
    fixture.checkout("main");
    fixture.cabaret.set_permanent(&id("child"), true, &BTreeSet::new()).unwrap();
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
    assert!(!fixture.snapshot("child").archived);
}

#[test]
fn unreviewed_refuses_unless_allowed() {
    let fixture = diverged();
    fixture.commit("child", &[("more.txt", "more\n")]);
    let tip = fixture.tip("main");
    expect!["refused: files left to review by: alice@example.com"].assert_eq(&land(&fixture, "child"));
    assert_eq!(fixture.tip("main"), tip);
    expect!["landed into main"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::Unreviewed]),
    ));
}

#[test]
fn crs_left_refuse_unless_allowed() {
    let fixture = diverged();
    fixture.commit("child", &[("later.txt", "CR-soon: polish\n")]);
    fixture.commit("child", &[("asks.txt", "CR: finish\n")]);
    fixture.mark_all("child");
    expect!["refused: CRs left to fix in asks.txt"].assert_eq(&land(&fixture, "child"));
    let allow = BTreeSet::from([SafeguardKind::UnfixedCrs]);
    expect!["landed into main"].assert_eq(&land_allowing(&fixture, "child", &allow));
}

#[test]
fn unendorsed_refuses_unless_allowed() {
    let fixture = diverged();
    fixture.cabaret.unendorse(&id("child")).unwrap();
    let tip = fixture.tip("main");
    expect!["refused: owners not yet endorsed: alice@example.com"].assert_eq(&land(&fixture, "child"));
    assert_eq!(fixture.tip("main"), tip);
    expect!["landed into main"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::Unendorsed]),
    ));
}

#[test]
fn forge_account_owner_reviews_by_approving_at_a_commit() {
    let fixture = diverged();
    let carol = Identity("github:carol".into());
    let event = |id: &str, time, actions| ForgeEvent {
        id: id.parse().unwrap(),
        place: PLACE,
        author: carol.clone(),
        time,
        actions,
    };
    let requested = event("requested", 20, vec![LogAction::AddOwner { owner: carol.clone() }]);
    fixture.cabaret.import_forge_events(&id("child"), &[requested]).unwrap();
    // A change with a forge change lands through the forge, so only what landing would do is asked.
    let would_land = || {
        outcome(fixture.cabaret.land_dry_run(&id("child"), &BTreeSet::new()), |parent| {
            format!("would land into {parent}")
        })
    };
    expect!["refused: files left to review by: github:carol; owners not yet endorsed: github:carol"]
        .assert_eq(&would_land());
    let approval = |time, revision| {
        let actions = vec![
            LogAction::MarkAll { reviewer: carol.clone(), revision },
            LogAction::Endorse { endorser: carol.clone() },
        ];
        event(&format!("approved-{time}"), time, actions)
    };
    fixture.cabaret.import_forge_events(&id("child"), &[approval(30, fixture.tip("child"))]).unwrap();
    expect!["would land into main"].assert_eq(&would_land());
    fixture.commit("child", &[("more.txt", "more\n")]);
    fixture.mark_all("child");
    expect!["refused: files left to review by: github:carol"].assert_eq(&would_land());
    fixture.cabaret.import_forge_events(&id("child"), &[approval(40, fixture.tip("child"))]).unwrap();
    expect!["would land into main"].assert_eq(&would_land());
}

#[test]
fn forge_author_owes_no_review_of_what_they_wrote() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.branch("child", "main");
    fixture.commit("child", &[("child.txt", "child\n")]);
    let (carol, dave) = (Identity("github:carol".into()), Identity("github:dave".into()));
    let opened = ForgeEvent {
        id: "opened".parse().unwrap(),
        place: PLACE,
        author: carol.clone(),
        time: 20,
        actions: vec![
            LogAction::AddOwner { owner: carol.clone() },
            LogAction::SetForgeAuthor { author: carol.clone() },
            LogAction::Endorse { endorser: carol.clone() },
            LogAction::AddParent { parent: id("main") },
            LogAction::SetReviewing { reviewing: Reviewing::Owners },
        ],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[opened]).unwrap();
    let left = || shown(fixture.cabaret.review_left(&id("child")).unwrap());
    expect!["it has fewer owners (1) than the 2 it is to have"].assert_eq(&left());
    let approved = ForgeEvent {
        id: "approved".parse().unwrap(),
        place: PLACE,
        author: dave.clone(),
        time: 30,
        actions: vec![
            LogAction::AddOwner { owner: dave.clone() },
            LogAction::MarkAll { reviewer: dave.clone(), revision: fixture.tip("child") },
            LogAction::Endorse { endorser: dave },
        ],
    };
    fixture.cabaret.import_forge_events(&id("child"), &[approved]).unwrap();
    expect![""].assert_eq(&left());
    fixture.commit("child", &[("child.txt", "more\n")]);
    expect!["files left to review by: github:dave"].assert_eq(&left());
}

#[test]
fn endorsement_outlasts_later_commits() {
    let fixture = diverged();
    fixture.commit("child", &[("more.txt", "more\n")]);
    fixture.mark_all("child");
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
}

#[test]
fn each_safeguard_needs_allowing() {
    let fixture = diverged();
    fixture.cabaret.set_owners(&id("child"), &[bob()].into(), &BTreeSet::new()).unwrap();
    expect!["refused: you (alice@example.com) are not an owner (owners: bob@example.com); files left to review by: bob@example.com; owners not yet endorsed: bob@example.com"].assert_eq(&land(&fixture, "child"));
    expect!["refused: you (alice@example.com) are not an owner (owners: bob@example.com); owners not yet endorsed: bob@example.com"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::Unreviewed]),
    ));
    expect!["refused: owners not yet endorsed: bob@example.com"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::Unreviewed, SafeguardKind::NonOwner]),
    ));
}

#[test]
fn unfixed_parents_refuse_unless_allowed() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.mark_all("child");
    fixture.endorse("child");
    fixture.archive("parent");
    expect!["refused: its parents need fixing, to main"].assert_eq(&land(&fixture, "child"));
    expect!["landed into parent"].assert_eq(&land_allowing(
        &fixture,
        "child",
        &BTreeSet::from([SafeguardKind::UnfixedParents]),
    ));
}

#[test]
fn fixed_parents_land_past_archived_parent() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.create("child", "parent", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.mark_all("child");
    fixture.endorse("child");
    fixture.archive("parent");
    fixture.cabaret.fix_parents(&id("child"), &BTreeSet::new()).unwrap();
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
}

#[test]
fn landing_fixes_parents_of_children() {
    let fixture = diverged();
    fixture.create("grandchild", "child", &alice());
    fixture.commit("grandchild", &[("grandchild.txt", "grandchild\n")]);
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
    expect![[r#"
        grandchild
          parents main
          owners alice@example.com
          title grandchild
          base 7375f870
          diff +grandchild.txt
    "#]]
    .assert_eq(&fixture.describe("grandchild"));
}

#[test]
fn child_whose_base_would_move_is_left_to_fix() {
    let fixture = diverged();
    fixture.create("dropped", "main", &alice());
    fixture.commit("dropped", &[("dropped.txt", "dropped\n")]);
    fixture.cabaret.create(&id("join"), "join", &nebts![id("child"), id("dropped")], &alice(), &short_id()).unwrap();
    fixture.create("last", "child", &alice());
    fixture.archive("dropped");
    expect!["landed into main"].assert_eq(&land(&fixture, "child"));
    let parents = |change: &str| format!("{:?}", fixture.snapshot(change).parents);
    expect![[r#"{"child", "dropped"}"#]].assert_eq(&parents("join"));
    expect![[r#"{"main"}"#]].assert_eq(&parents("last"));
}

#[test]
fn child_failing_to_be_fixed_is_named_once_the_rest_are() {
    let fixture = diverged();
    fixture.create("broken", "child", &alice());
    fixture.create("last", "child", &alice());
    std::fs::write(format!("{}/refs/cabaret/changes/broken.lock", fixture.repo_dir()), "").unwrap();
    expect![[r#"error: landed into main, but failed to fix the parents of broken: Could not prepare reference edit, reference="refs/cabaret/changes/broken""#]]
        .assert_eq(&land(&fixture, "child"));
    expect![[r#"{"main"}"#]].assert_eq(&format!("{:?}", fixture.snapshot("last").parents));
}

#[test]
fn errors_come_before_safeguards() {
    let fixture = diverged();
    fixture.cabaret.set_owners(&id("child"), &[bob()].into(), &BTreeSet::new()).unwrap();
    fixture.archive("child");
    expect!["error: child is archived"].assert_eq(&land(&fixture, "child"));
}

/// The foot of `change`'s page, from where it lists what landed in it.
fn landed(fixture: &Fixture, change: &str) -> String {
    let page = fixture.cabaret.show_text(&id(change)).unwrap().to_string();
    page.find("Landed:").map_or_else(String::new, |start| page[start..].to_owned())
}

/// Create `change` under `parent` with a file of its own, and land it once alice has approved it.
fn land_new(fixture: &Fixture, change: &str, parent: &str) {
    fixture.create(change, parent, &alice());
    fixture.commit(change, &[(&format!("{change}.txt"), "new\n")]);
    fixture.mark_all(change);
    fixture.endorse(change);
    expect![[""]].assert_eq(&land(fixture, change).replace(&format!("landed into {parent}"), ""));
}

#[test]
fn page_lists_changes_landed_since_bases_latest_first() {
    let fixture = Fixture::new();
    fixture.solo_root("main", &[("shared.txt", "shared\n")]);
    land_new(&fixture, "early", "main");
    fixture.create("feature", "main", &alice());
    fixture.commit("feature", &[("feature.txt", "feature\n")]);
    fixture.mark_all("feature");
    expect![""].assert_eq(&landed(&fixture, "feature"));

    fixture.create("first", "feature", &alice());
    fixture.cabaret.set_title(&id("first"), Some("Add the first part".into()), &BTreeSet::new()).unwrap();
    land_new(&fixture, "second", "feature");
    fixture.commit("first", &[("first.txt", "first\n")]);
    fixture.mark_all("first");
    fixture.endorse("first");
    expect!["landed into feature"].assert_eq(&land(&fixture, "first"));
    land_new(&fixture, "late", "main");
    fixture.cabaret.rebase(&id("feature"), None, &BTreeSet::new()).unwrap();
    expect![[r#"
        Landed:
        first Add the first part
        second
    "#]]
    .assert_eq(&landed(&fixture, "feature"));
    expect![[r#"
        Landed:
        late
        early
    "#]]
    .assert_eq(&landed(&fixture, "main"));

    fixture.mark_all("feature");
    fixture.endorse("feature");
    expect!["landed into main"].assert_eq(&land(&fixture, "feature"));
    expect![[r#"
        Landed:
        feature
        late
        early
    "#]]
    .assert_eq(&landed(&fixture, "main"));
    expect![[r#"
        Landed:
        first Add the first part
        second
    "#]]
    .assert_eq(&landed(&fixture, "feature"));
}

#[test]
fn root_lists_only_its_latest_lands() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    let base = fixture.tip("main");
    // Recorded rather than landed, as landing this many is slow.
    let (commits, received): (Vec<_>, Vec<_>) = (0..51)
        .map(|i| {
            let change = format!("change-{i}");
            let commit = fixture.commit("main", &[("landed.txt", &change)]);
            let land =
                LogAction::Land { revision: commit, bases: NEBTreeSet::new(base), commit, into: Some(id("main")) };
            fixture.move_log(&change, fixture.log_commit(&[commit], i, &[land]));
            (commit, LogAction::Receive { change: id(&change), commit })
        })
        .unzip();
    fixture.move_log("main", fixture.log_commit(&commits, 51, &received));
    let landed = landed(&fixture, "main");
    let lines: Vec<&str> = landed.lines().collect();
    expect![[r#"
        [
            "change-50",
            "change-1",
            "(earlier ones not shown)",
        ]
    "#]]
    .assert_debug_eq(&[lines[1], lines[50], lines[51]]);
}

#[test]
fn fewer_owners_than_repository_asks_refuse_unless_allowed() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("child", "main", &alice());
    fixture.commit("child", &[("child.txt", "child\n")]);
    fixture.mark_all("child");
    fixture.endorse("child");
    let land = |allow: &[SafeguardKind]| match fixture.cabaret.land(&id("child"), &allow.iter().copied().collect()) {
        Ok(landing) => format!("landed into {}", landed_into(landing)),
        Err(error) => format!("{error:?}"),
    };
    expect!["refused: it has fewer owners (1) than the 2 it is to have"].assert_eq(&land(&[]));
    expect!["landed into main"].assert_eq(&land(&[SafeguardKind::FewOwners]));
}
