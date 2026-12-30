use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use cabaret_config::Hints;
use cabaret_page::{CheckedOut, DiffView, NextStep, Standing, text};
use cabaret_types::{
    ChangeAt, ChangeId, ChangeSnapshot, ChangedFile, Cr, Identity, Land, Lands, LineCounts, Reviewing, RevisionId,
    Roles,
};
use expect_test::expect;
use nonempty_collections::nebts;

fn revision(digit: char) -> RevisionId { RevisionId(String::from(digit).repeat(40).parse().unwrap()) }

fn snapshot(title: Option<&str>, description: Option<&str>, owners: &[&str], parents: &[&str]) -> ChangeSnapshot {
    ChangeSnapshot {
        tip: revision('a'),
        bases: parents.iter().zip('1'..).map(|(_, digit)| revision(digit)).collect(),
        title: title.map(String::from),
        description: description.map(String::from),
        archived: false,
        landed: None,
        permanent: false,
        reviewing: Reviewing::None,
        owners: owners.iter().map(|owner| Identity((*owner).into())).collect(),
        endorsers: BTreeSet::new(),
        parents: parents.iter().map(|parent| parent.parse().unwrap()).collect(),
        review: BTreeMap::new(),
        workspace: None,
    }
}

fn uncounted(files: &[ChangedFile]) -> Vec<(ChangedFile, Option<LineCounts>)> {
    files.iter().map(|file| (file.clone(), None)).collect()
}

fn viewer() -> Identity { Identity("alice@example.com".into()) }

/// Checked out nowhere, with nothing to do.
fn standing() -> Standing {
    Standing {
        viewer: viewer(),
        workspace: CheckedOut::Nowhere,
        next_step: None,
        behind: BTreeSet::new(),
        left_landed: Vec::new(),
        conflicts: BTreeSet::new(),
        crs: Vec::new(),
    }
}

#[test]
fn a_show_page_is_headed_by_its_title_and_points_to_parents_by_id() {
    let change = snapshot(
        Some("Add the parser"),
        Some("A recursive descent parser.\n\nWith tests."),
        &["alice@example.com", "bob@example.com"],
        &["lexer", "tokens"],
    );
    let page = text::show(
        &"add-parser".parse::<ChangeId>().unwrap(),
        &change,
        &Standing { workspace: CheckedOut::In("/repo/add-parser".into()), ..standing() },
        Hints::Shown,
    );
    expect![[r#"
        Add the parser

        Id: add-parser
        Status: open
        Owners: alice@example.com, bob@example.com
        Endorsed by: (none)
        Reviewing: none
        Parents: lexer, tokens
        Tip: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
        Bases: 1111111111111111111111111111111111111111, 2222222222222222222222222222222222222222
        Workspace: /repo/add-parser


        Next step: (none)

        A recursive descent parser.

        With tests.
    "#]]
    .assert_eq(&page);
}

#[test]
fn bases_say_which_parents_have_moved_on() {
    let behind = BTreeSet::from(["main".parse::<ChangeId>().unwrap(), "other".parse().unwrap()]);
    let change = snapshot(None, None, &[], &["main", "other", "third"]);
    let id = "late".parse::<ChangeId>().unwrap();
    let page =
        text::show(&id, &change, &Standing { workspace: CheckedOut::Hidden, behind, ..standing() }, Hints::Shown);
    let shown = page;
    expect!["Bases: 1111111111111111111111111111111111111111, 2222222222222222222222222222222222222222, 3333333333333333333333333333333333333333  behind main, other"].assert_eq(shown.lines().find(|line| line.starts_with("Bases:")).unwrap());
}

#[test]
fn a_bare_show_page_marks_what_is_missing() {
    let page = text::show(
        &"bare".parse::<ChangeId>().unwrap(),
        &snapshot(None, None, &[], &[]),
        &Standing { ..standing() },
        Hints::Shown,
    );
    expect![[r#"
        bare

        Id: bare
        Status: open
        Owners: (none)
        Endorsed by: (none)
        Reviewing: none
        Parents: (none)
        Tip: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
        Bases: (none)
        Workspace: (none)


        Next step: (none)

        (no description)
    "#]]
    .assert_eq(&page);
}

#[test]
fn show_page_status_is_archived_else_permanent_else_open() {
    let status = |archived: bool, permanent: bool| {
        let change = ChangeSnapshot { archived, permanent, ..snapshot(None, None, &[], &[]) };
        let page = text::show(&"trunk".parse::<ChangeId>().unwrap(), &change, &Standing { ..standing() }, Hints::Shown);
        page.lines().find(|line| line.starts_with("Status:")).unwrap().to_owned()
    };
    expect!["Status: open"].assert_eq(&status(false, false));
    expect!["Status: permanent"].assert_eq(&status(false, true));
    expect!["Status: archived"].assert_eq(&status(true, false));
    expect!["Status: archived"].assert_eq(&status(true, true));
}

#[test]
fn landed_changes_are_listed_by_id_and_title() {
    let land = |change: &str, title: &str| Land {
        change: change.parse().unwrap(),
        commit: revision('c'),
        title: title.to_owned(),
    };
    let landed = Lands { latest: vec![land("lexer", "Add the lexer"), land("untitled", "untitled")], earlier: true };
    let page = text::landed(&landed);
    expect![[r#"

        Landed:
        lexer Add the lexer
        untitled
        (earlier ones not shown)
    "#]]
    .assert_eq(&page);
    expect![""].assert_eq(&text::landed(&Lands::default()));
}

#[test]
fn show_page_of_landed_change_shows_commit_that_landed_it() {
    let change =
        ChangeSnapshot { archived: true, landed: Some(revision('b')), ..snapshot(None, None, &[], &["trunk"]) };
    let page = text::show(&"feature".parse::<ChangeId>().unwrap(), &change, &Standing { ..standing() }, Hints::Shown);
    expect![[r#"
        feature

        Id: feature
        Status: archived
        Owners: (none)
        Endorsed by: (none)
        Reviewing: none
        Parents: trunk
        Tip: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
        Bases: 1111111111111111111111111111111111111111
        Landed at: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
        Workspace: (none)


        Next step: (none)

        (no description)
    "#]]
    .assert_eq(&page);
}

#[test]
fn a_diff_page_lists_each_file() {
    let path = |path: &str| path.parse().unwrap();
    let files = [
        ChangedFile::Added { path: path("src/new.rs") },
        ChangedFile::Deleted { path: path("src/old.rs") },
        ChangedFile::Modified { path: path("src/lib.rs") },
        ChangedFile::Renamed { from: path("a.rs"), path: path("b.rs") },
        ChangedFile::Copied { from: path("c.rs"), path: path("d.rs") },
    ];
    let page = text::files(
        &"change".parse::<ChangeId>().unwrap(),
        Some("Tidy the parser"),
        DiffView::Diff,
        &uncounted(&files),
    );
    expect![[r#"
        Tidy the parser · changed files

        ◌ src/
        ├─○ new.rs
        ├─○ old.rs
        ╰─○ lib.rs
        ○ b.rs ← moved from a.rs
        ○ d.rs ← copied from c.rs
    "#]]
    .assert_eq(&page);
}

#[test]
fn an_empty_diff_page_says_so() {
    let page = text::files(&"empty".parse::<ChangeId>().unwrap(), None, DiffView::Diff, &[]);
    expect![[r#"
        empty · changed files

        no changed files
    "#]]
    .assert_eq(&page);
}

#[test]
fn a_review_page_lists_each_unreviewed_file() {
    let path = |path: &str| path.parse().unwrap();
    let files = [ChangedFile::Modified { path: path("src/lib.rs") }, ChangedFile::Added { path: path("src/new.rs") }];
    let page = text::files(&"change".parse::<ChangeId>().unwrap(), None, DiffView::Review, &uncounted(&files));
    expect![[r#"
        change · unreviewed files

        ◌ src/
        ├─○ lib.rs
        ╰─○ new.rs
    "#]]
    .assert_eq(&page);
}

#[test]
fn an_empty_review_page_says_so() {
    let page = text::files(&"reviewed".parse::<ChangeId>().unwrap(), None, DiffView::Review, &[]);
    expect![[r#"
        reviewed · unreviewed files

        no unreviewed files
    "#]]
    .assert_eq(&page);
}

#[test]
fn a_workspace_page_lists_each_file_on_disk() {
    let path = |path: &str| path.parse().unwrap();
    let files = [
        ChangedFile::Modified { path: path("src/lib.rs") },
        ChangedFile::Renamed { from: path("a.rs"), path: path("b.rs") },
    ];
    let change = "change".parse::<ChangeId>().unwrap();
    expect![[r#"
        change · uncommitted files

        ○ src/lib.rs
        ○ b.rs ← moved from a.rs
    "#]]
    .assert_eq(&text::files(&change, None, DiffView::Workspace, &uncounted(&files)));
    expect![[r#"
        change · uncommitted files

        no uncommitted files
    "#]]
    .assert_eq(&text::files(&change, None, DiffView::Workspace, &[]));
}

#[test]
fn file_tree_compacts_paths() {
    let files: Vec<_> =
        ["tests/parser/basic.rs", "src/parser/tokens.rs", "README.md", "src/main.rs", "src/parser/expression.rs"]
            .into_iter()
            .map(|path| ChangedFile::Modified { path: path.parse().unwrap() })
            .collect();
    let change = "tree".parse::<ChangeId>().unwrap();
    let page = text::files(&change, None, DiffView::Diff, &uncounted(&files));
    expect![[r#"
        tree · changed files

        ○ tests/parser/basic.rs
        ◌ src/
        ├─◌ parser/
        │ ├─○ tokens.rs
        │ ╰─○ expression.rs
        ╰─○ main.rs
        ○ README.md
    "#]]
    .assert_eq(&page);
    // Every view has the same shape; only its heading differs.
    let tree = |page: &str| page.lines().skip(1).map(str::to_owned).collect::<Vec<_>>();
    for other in [
        text::files(&change, None, DiffView::Review, &uncounted(&files)),
        text::files(&change, None, DiffView::Workspace, &uncounted(&files)),
    ] {
        assert_eq!(tree(&page), tree(&other));
    }
    let single = text::files(&change, None, DiffView::Review, &uncounted(&files[..1]));
    expect![[r#"
        tree · unreviewed files

        ○ tests/parser/basic.rs
    "#]]
    .assert_eq(&single);
}

#[test]
fn moves_and_copies_live_once_at_the_destination() {
    let path = |p: &str| p.parse().unwrap();
    let files = [
        ChangedFile::Renamed { from: path("old/tokens.rs"), path: path("src/parser/tokens.rs") },
        ChangedFile::Copied { from: path("shared/helper.rs"), path: path("src/parser/helper.rs") },
        ChangedFile::Renamed { from: path("src/parser/old.rs"), path: path("src/parser/new.rs") },
    ];
    let page = text::files(&"tree".parse::<ChangeId>().unwrap(), None, DiffView::Review, &uncounted(&files));
    expect![[r#"
        tree · unreviewed files

        ◌ src/parser/
        ├─○ tokens.rs ← moved from old/tokens.rs
        ├─○ helper.rs ← copied from shared/helper.rs
        ╰─○ new.rs ← moved from old.rs
    "#]]
    .assert_eq(&page);
}

#[test]
fn file_tree_preserves_a_deleted_file_replaced_by_a_directory() {
    let path = |p: &str| p.parse().unwrap();
    let files = [
        ChangedFile::Deleted { path: path("src/item") },
        ChangedFile::Added { path: path("src/item/child.rs") },
        ChangedFile::Modified { path: path("src/item-other.rs") },
    ];
    let page = text::files(&"tree".parse::<ChangeId>().unwrap(), None, DiffView::Workspace, &uncounted(&files));
    expect![[r#"
        tree · uncommitted files

        ◌ src/
        ├─○ item
        ├─◌ item/
        │ ╰─○ child.rs
        ╰─○ item-other.rs
    "#]]
    .assert_eq(&page);
}

#[test]
fn hidden_workspaces_are_left_off_a_changes_pages() {
    let change = "change".parse::<ChangeId>().unwrap();
    let shown = text::show(
        &change,
        &snapshot(None, None, &[], &[]),
        &Standing { workspace: CheckedOut::Hidden, ..standing() },
        Hints::Shown,
    );
    assert!(!shown.contains("Workspace"), "{shown}");
}

fn next_step(page: &str) -> &str { page.lines().find(|line| line.starts_with("Next step:")).unwrap() }

#[test]
fn show_page_next_step_hints_keys_viewer_may_press() {
    let change = |id: &str| id.parse::<ChangeId>().unwrap();
    let identity = |id: &str| Identity(id.into());
    let steps = [
        NextStep::Unarchive,
        NextStep::AddCode,
        NextStep::ResolveConflicts { files: nebts!["a.txt".parse().unwrap(), "b.txt".parse().unwrap()] },
        NextStep::ResolveParentConflicts { parents: nebts![change("lexer")] },
        NextStep::Rebase { parents: nebts![change("lexer"), change("tokens")] },
        NextStep::Review { reviewers: nebts![identity("alice@example.com"), identity("bob@example.com")] },
        NextStep::Review { reviewers: nebts![identity("bob@example.com")] },
        NextStep::LandParents { parents: nebts![change("lexer"), change("tokens")] },
        NextStep::Land { into: "lexer".parse().unwrap() },
    ];
    let mut out = String::new();
    for (heading, owners) in [("owned by viewer", "alice@example.com"), ("owned by another", "bob@example.com")] {
        writeln!(out, "{heading}:").unwrap();
        let change = snapshot(None, None, &[owners], &[]);
        for step in &steps {
            let page = text::show(
                &"parser".parse::<ChangeId>().unwrap(),
                &change,
                &Standing { next_step: Some(step.clone()), ..standing() },
                Hints::Shown,
            );
            writeln!(out, "{}", next_step(&page)).unwrap();
        }
    }
    expect![[r#"
        owned by viewer:
        Next step: [!a] unarchive for commits made since
        Next step: add code
        Next step: resolve conflicts in a.txt, b.txt
        Next step: [^] resolve conflicts in lexer
        Next step: [!r] rebase onto lexer, tokens
        Next step: [r] review by alice@example.com, bob@example.com
        Next step: review by bob@example.com
        Next step: [^] land parents lexer, tokens
        Next step: [!l] land into lexer
        owned by another:
        Next step: unarchive for commits made since
        Next step: add code
        Next step: resolve conflicts in a.txt, b.txt
        Next step: [^] resolve conflicts in lexer
        Next step: rebase onto lexer, tokens
        Next step: [r] review by alice@example.com, bob@example.com
        Next step: review by bob@example.com
        Next step: [^] land parents lexer, tokens
        Next step: land into lexer
    "#]]
    .assert_eq(&out);
}

#[test]
fn crs_follow_the_description() {
    let path = "src/lib.rs".parse().unwrap();
    let page = text::show(
        &"parser".parse::<ChangeId>().unwrap(),
        &snapshot(None, None, &["alice@example.com"], &["main"]),
        &Standing {
            crs: Cr::all(
                &path,
                b"// CR: asks owners\n\n// CR(alice@example.com for bob@example.com): asks bob\n// CR-soon: later\n",
                &Roles::default(),
            ),
            ..standing()
        },
        Hints::Hidden,
    );
    let (_, page) = page.split_once("(no description)\n").unwrap();
    expect![[r#"

        CRs:
        src/lib.rs:1: // CR: asks owners
        src/lib.rs:3: // CR(alice@example.com for bob@example.com): asks bob
        src/lib.rs:4: // CR-soon: later
    "#]]
    .assert_eq(page);
}

#[test]
fn hidden_next_step_hint_keeps_the_action() {
    let page = text::show(
        &"parser".parse::<ChangeId>().unwrap(),
        &snapshot(None, None, &["alice@example.com"], &["main"]),
        &Standing {
            workspace: CheckedOut::In("/repo/parser".into()),
            next_step: Some(NextStep::Rebase { parents: nebts!["main".parse().unwrap()] }),
            ..standing()
        },
        Hints::Hidden,
    );
    expect!["Next step: rebase onto main"].assert_eq(next_step(&page));
}

#[test]
fn a_land_page_shows_the_change_as_it_landed_and_changes_nothing() {
    let mut landed = ChangeSnapshot {
        archived: true,
        landed: Some(revision('c')),
        ..snapshot(Some("Add the lexer"), Some("Tokens first."), &["alice@example.com"], &["trunk"])
    };
    landed.endorsers.insert(viewer());
    let change = "lexer".parse::<ChangeId>().unwrap();
    let page = text::land(&change, &landed);
    expect![[r#"
        Add the lexer · as landed

        Id: lexer
        Landed in: trunk
        Landed at: cccccccccccccccccccccccccccccccccccccccc
        Owners: alice@example.com
        Endorsed by: alice@example.com
        Tip: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
        Bases: 1111111111111111111111111111111111111111

        Tokens first.
    "#]]
    .assert_eq(&page);
}

#[test]
fn files_of_a_land_say_so() {
    let change = "lexer".parse::<ChangeId>().unwrap();
    let at = ChangeAt { change: &change, land: Some(revision('c')) };
    let files = [ChangedFile::Added { path: "src/lexer.rs".parse().unwrap() }];
    let page = text::files(at, None, DiffView::Diff, &uncounted(&files));
    expect![[r#"
        lexer · changed files · as landed

        ○ src/lexer.rs
    "#]]
    .assert_eq(&page);
}
