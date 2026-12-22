use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use cabaret_config::Hints;
use cabaret_page::{CheckedOut, DiffView, Fold, Line, NextStep, Segment, Standing, TabCounts, Target, Text};
use cabaret_types::{
    ChangeAt, ChangeId, ChangeSnapshot, ChangedFile, Cr, FileVersion, Hunks, Identity, Land, Lands, LineCounts,
    Reviewing, RevisionId, Roles,
};
use expect_test::expect;
use gix::objs::tree::EntryKind;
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
        crs: Vec::new(),
    }
}

fn describe(target: &Target) -> String {
    let paths = |files: &[ChangedFile]| {
        files.iter().map(|file| file.paths().last().unwrap().to_string()).collect::<Vec<_>>().join(",")
    };
    let at = |land: &Option<RevisionId>| land.map_or_else(String::new, |land| format!("@{}", &land.to_string()[..4]));
    match target {
        Target::Change { change, context, land } => {
            format!("{}:{change}{}", if *context { "context" } else { "change" }, at(land))
        }
        Target::Home { section } => format!("home:{section:?}"),
        Target::Files { view, change, land } => {
            format!("files:{}:{change}{}", format!("{view:?}").to_lowercase(), at(land))
        }
        Target::Diff { view, change, land, files } => {
            format!("{}:{change}{}:{}", format!("{view:?}").to_lowercase(), at(land), paths(files))
        }
        Target::Line { change, path, line } => format!("line:{change}:{path}:{line}"),
        Target::Title { change } => format!("title:{change}"),
        Target::Description { change } => format!("description:{change}"),
        Target::Owners { change } => format!("owners:{change}"),
        Target::Endorsers { change } => format!("endorsers:{change}"),
        Target::Bases { change } => format!("bases:{change}"),
        Target::Status { change } => format!("status:{change}"),
        Target::Reviewing { change } => format!("reviewing:{change}"),
        Target::Parents { change } => format!("parents:{change}"),
    }
}

/// Each segment as `text`, `[Tag|text]`, or `[Tag>target|text]`; a line's own target follows `=>`,
/// and the cursor's line, unless it starts at the top, ends with `<cursor>`.
pub fn markup(page: &Text) -> String {
    let mut out = String::new();
    for (i, line) in page.lines.iter().enumerate() {
        for Segment { text, tag, target } in &line.segments {
            match (tag, target) {
                (None, None) => out.push_str(text),
                (tag, target) => {
                    out.push('[');
                    if let Some(tag) = tag {
                        write!(out, "{tag:?}").unwrap();
                    }
                    if let Some(target) = target {
                        write!(out, ">{}", describe(target)).unwrap();
                    }
                    write!(out, "|{text}]").unwrap();
                }
            }
        }
        if let Some(target) = &line.target {
            write!(out, " => {}", describe(target)).unwrap();
        }
        if page.cursor != 0 && u32::try_from(i).unwrap() == page.cursor {
            out.push_str(" <cursor>");
        }
        out.push('\n');
    }
    out
}

#[test]
fn a_show_page_is_headed_by_its_title_and_points_to_parents_by_id() {
    let change = snapshot(
        Some("Add the parser"),
        Some("A recursive descent parser.\n\nWith tests."),
        &["alice@example.com", "bob@example.com"],
        &["lexer", "tokens"],
    );
    let page = Text::show(
        &"add-parser".parse::<ChangeId>().unwrap(),
        &change,
        &Standing { workspace: CheckedOut::In("/repo/add-parser".into()), ..standing() },
        Hints::Shown,
    );
    expect![[r#"
        [Heading|Add the parser] => title:add-parser

        [Label|Id:] [ChangeId|add-parser]
        [Label|Status:] open => status:add-parser
        [Label|Owners:] alice@example.com, bob@example.com => owners:add-parser
        [Label|Endorsed by:] [Muted|(none)] => endorsers:add-parser
        [Label|Reviewing:] none => reviewing:add-parser
        [Label|Parents:] [ChangeId>change:lexer|lexer], [ChangeId>change:tokens|tokens] => parents:add-parser
        [Label|Tip:] [Revision|aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa]
        [Label|Bases:] [Revision|1111111111111111111111111111111111111111], [Revision|2222222222222222222222222222222222222222] => bases:add-parser
        [Label|Workspace:] /repo/add-parser


        [Label|Next step:] [Muted|(none)]

        A recursive descent parser. => description:add-parser
         => description:add-parser
        With tests. => description:add-parser
    "#]]
    .assert_eq(&markup(&page));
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
    .assert_eq(&page.to_string());
}

#[test]
fn bases_say_which_parents_have_moved_on() {
    let behind = BTreeSet::from(["main".parse::<ChangeId>().unwrap(), "other".parse().unwrap()]);
    let change = snapshot(None, None, &[], &["main", "other", "third"]);
    let id = "late".parse::<ChangeId>().unwrap();
    let page =
        Text::show(&id, &change, &Standing { workspace: CheckedOut::Hidden, behind, ..standing() }, Hints::Shown);
    let shown = page.to_string();
    expect!["Bases: 1111111111111111111111111111111111111111, 2222222222222222222222222222222222222222, 3333333333333333333333333333333333333333  behind main, other"].assert_eq(shown.lines().find(|line| line.starts_with("Bases:")).unwrap());
}

#[test]
fn a_bare_show_page_marks_what_is_missing() {
    let page = Text::show(
        &"bare".parse::<ChangeId>().unwrap(),
        &snapshot(None, None, &[], &[]),
        &Standing { ..standing() },
        Hints::Shown,
    );
    expect![[r#"
        [Heading|bare] => title:bare

        [Label|Id:] [ChangeId|bare]
        [Label|Status:] open => status:bare
        [Label|Owners:] [Muted|(none)] => owners:bare
        [Label|Endorsed by:] [Muted|(none)] => endorsers:bare
        [Label|Reviewing:] none => reviewing:bare
        [Label|Parents:] [Muted|(none)] => parents:bare
        [Label|Tip:] [Revision|aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa]
        [Label|Bases:] [Muted|(none)] => bases:bare
        [Label|Workspace:] [Muted|(none)]


        [Label|Next step:] [Muted|(none)]

        [Muted|(no description)] => description:bare
    "#]]
    .assert_eq(&markup(&page));
}

#[test]
fn show_page_status_is_archived_else_permanent_else_open() {
    let status = |archived: bool, permanent: bool| {
        let change = ChangeSnapshot { archived, permanent, ..snapshot(None, None, &[], &[]) };
        let page = Text::show(&"trunk".parse::<ChangeId>().unwrap(), &change, &Standing { ..standing() }, Hints::Shown);
        page.to_string().lines().find(|line| line.starts_with("Status:")).unwrap().to_owned()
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
    let page = Text::landed(&landed);
    expect![[r#"

        [Label|Landed:]
        [ChangeId|lexer] Add the lexer => change:lexer@cccc
        [ChangeId|untitled] => change:untitled@cccc
        [Muted|(earlier ones not shown)]
    "#]]
    .assert_eq(&markup(&page));
    expect![""].assert_eq(&markup(&Text::landed(&Lands::default())));
}

#[test]
fn show_page_of_landed_change_shows_commit_that_landed_it() {
    let change =
        ChangeSnapshot { archived: true, landed: Some(revision('b')), ..snapshot(None, None, &[], &["trunk"]) };
    let page = Text::show(&"feature".parse::<ChangeId>().unwrap(), &change, &Standing { ..standing() }, Hints::Shown);
    expect![[r#"
        [Heading|feature] => title:feature

        [Label|Id:] [ChangeId|feature]
        [Label|Status:] archived => status:feature
        [Label|Owners:] [Muted|(none)] => owners:feature
        [Label|Endorsed by:] [Muted|(none)] => endorsers:feature
        [Label|Reviewing:] none => reviewing:feature
        [Label|Parents:] [ChangeId>change:trunk|trunk] => parents:feature
        [Label|Tip:] [Revision|aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa]
        [Label|Bases:] [Revision|1111111111111111111111111111111111111111] => bases:feature
        [Label|Landed at:] [Revision|bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb]
        [Label|Workspace:] [Muted|(none)]


        [Label|Next step:] [Muted|(none)]

        [Muted|(no description)] => description:feature
    "#]]
    .assert_eq(&markup(&page));
}

#[test]
fn a_diff_page_targets_each_file() {
    let path = |path: &str| path.parse().unwrap();
    let files = [
        ChangedFile::Added { path: path("src/new.rs") },
        ChangedFile::Deleted { path: path("src/old.rs") },
        ChangedFile::Modified { path: path("src/lib.rs") },
        ChangedFile::Renamed { from: path("a.rs"), path: path("b.rs") },
        ChangedFile::Copied { from: path("c.rs"), path: path("d.rs") },
    ];
    let page = Text::files(
        &"change".parse::<ChangeId>().unwrap(),
        Some("Tidy the parser"),
        DiffView::Diff,
        &uncounted(&files),
    );
    expect![[r#"
        [Heading|Tidy the parser][Muted| · changed files]

        ◌ [Label|src/] => diff:change:src/new.rs,src/old.rs,src/lib.rs
        ├─○ [Added|new.rs] => diff:change:src/new.rs <cursor>
        ├─○ [Deleted|old.rs] => diff:change:src/old.rs
        ╰─○ [Modified|lib.rs] => diff:change:src/lib.rs
        ○ [Renamed|b.rs][Muted| ← moved from a.rs] => diff:change:b.rs
        ○ [Copied|d.rs][Muted| ← copied from c.rs] => diff:change:d.rs
    "#]]
    .assert_eq(&markup(&page));
}

#[test]
fn an_empty_diff_page_says_so() {
    let page = Text::files(&"empty".parse::<ChangeId>().unwrap(), None, DiffView::Diff, &[]);
    expect![[r#"
        [Heading|empty][Muted| · changed files]

        [Muted|no changed files]
    "#]]
    .assert_eq(&markup(&page));
}

#[test]
fn a_review_page_targets_each_unreviewed_file() {
    let path = |path: &str| path.parse().unwrap();
    let files = [ChangedFile::Modified { path: path("src/lib.rs") }, ChangedFile::Added { path: path("src/new.rs") }];
    let page = Text::files(&"change".parse::<ChangeId>().unwrap(), None, DiffView::Review, &uncounted(&files));
    expect![[r#"
        [Heading|change][Muted| · unreviewed files]

        ◌ [Label|src/] => review:change:src/lib.rs,src/new.rs
        ├─○ [Modified|lib.rs] => review:change:src/lib.rs <cursor>
        ╰─○ [Added|new.rs] => review:change:src/new.rs
    "#]]
    .assert_eq(&markup(&page));
}

#[test]
fn an_empty_review_page_says_so() {
    let page = Text::files(&"reviewed".parse::<ChangeId>().unwrap(), None, DiffView::Review, &[]);
    expect![[r#"
        [Heading|reviewed][Muted| · unreviewed files]

        [Muted|no unreviewed files]
    "#]]
    .assert_eq(&markup(&page));
}

#[test]
fn a_workspace_page_targets_each_file_on_disk() {
    let path = |path: &str| path.parse().unwrap();
    let files = [
        ChangedFile::Modified { path: path("src/lib.rs") },
        ChangedFile::Renamed { from: path("a.rs"), path: path("b.rs") },
    ];
    let change = "change".parse::<ChangeId>().unwrap();
    expect![[r#"
        [Heading|change][Muted| · uncommitted files]

        ○ [Modified|src/lib.rs] => workspace:change:src/lib.rs <cursor>
        ○ [Renamed|b.rs][Muted| ← moved from a.rs] => workspace:change:b.rs
    "#]]
    .assert_eq(&markup(&Text::files(&change, None, DiffView::Workspace, &uncounted(&files))));
    expect![[r#"
        [Heading|change][Muted| · uncommitted files]

        [Muted|no uncommitted files]
    "#]]
    .assert_eq(&markup(&Text::files(&change, None, DiffView::Workspace, &[])));
}

#[test]
fn file_tree_compacts_paths_and_folds_nested_groups() {
    let files: Vec<_> =
        ["tests/parser/basic.rs", "src/parser/tokens.rs", "README.md", "src/main.rs", "src/parser/expression.rs"]
            .into_iter()
            .map(|path| ChangedFile::Modified { path: path.parse().unwrap() })
            .collect();
    let change = "tree".parse::<ChangeId>().unwrap();
    let page = Text::files(&change, None, DiffView::Diff, &uncounted(&files));
    expect![[r#"
        [Heading|tree][Muted| · changed files]

        ○ [Modified|tests/parser/basic.rs] => diff:tree:tests/parser/basic.rs <cursor>
        ◌ [Label|src/] => diff:tree:src/parser/tokens.rs,src/parser/expression.rs,src/main.rs
        ├─◌ [Label|parser/] => diff:tree:src/parser/tokens.rs,src/parser/expression.rs
        │ ├─○ [Modified|tokens.rs] => diff:tree:src/parser/tokens.rs
        │ ╰─○ [Modified|expression.rs] => diff:tree:src/parser/expression.rs
        ╰─○ [Modified|main.rs] => diff:tree:src/main.rs
        ○ [Modified|README.md] => diff:tree:README.md
    "#]]
    .assert_eq(&markup(&page));
    expect!["[Fold { start: 3, end: 7 }, Fold { start: 4, end: 6 }]"].assert_eq(&format!("{:?}", page.folds));
    // Every view has the same shape; only its heading and file targets differ.
    let tree = |page: &Text| page.to_string().lines().skip(1).map(str::to_owned).collect::<Vec<_>>();
    for other in [
        Text::files(&change, None, DiffView::Review, &uncounted(&files)),
        Text::files(&change, None, DiffView::Workspace, &uncounted(&files)),
    ] {
        assert_eq!(tree(&page), tree(&other));
        assert_eq!(page.folds, other.folds);
    }
    let single = Text::files(&change, None, DiffView::Review, &uncounted(&files[..1]));
    expect![[r#"
        tree · unreviewed files

        ○ tests/parser/basic.rs
    "#]]
    .assert_eq(&single.to_string());
    assert_eq!(single.folds, Vec::new());
}

#[test]
fn moves_and_copies_live_once_at_the_destination_with_their_original_targets() {
    let path = |p: &str| p.parse().unwrap();
    let files = [
        ChangedFile::Renamed { from: path("old/tokens.rs"), path: path("src/parser/tokens.rs") },
        ChangedFile::Copied { from: path("shared/helper.rs"), path: path("src/parser/helper.rs") },
        ChangedFile::Renamed { from: path("src/parser/old.rs"), path: path("src/parser/new.rs") },
    ];
    let page = Text::files(&"tree".parse::<ChangeId>().unwrap(), None, DiffView::Review, &uncounted(&files));
    expect![[r#"
        [Heading|tree][Muted| · unreviewed files]

        ◌ [Label|src/parser/] => review:tree:src/parser/tokens.rs,src/parser/helper.rs,src/parser/new.rs
        ├─○ [Renamed|tokens.rs][Muted| ← moved from old/tokens.rs] => review:tree:src/parser/tokens.rs <cursor>
        ├─○ [Copied|helper.rs][Muted| ← copied from shared/helper.rs] => review:tree:src/parser/helper.rs
        ╰─○ [Renamed|new.rs][Muted| ← moved from old.rs] => review:tree:src/parser/new.rs
    "#]]
    .assert_eq(&markup(&page));
    let targets: Vec<_> = page.lines.iter().filter_map(|line| line.target.as_ref()).collect();
    for file in files {
        assert!(targets.iter().any(
            |target| matches!(target, Target::Diff { view: DiffView::Review, files, .. } if *files == [file.clone()])
        ));
    }
}

#[test]
fn file_tree_preserves_a_deleted_file_replaced_by_a_directory() {
    let path = |p: &str| p.parse().unwrap();
    let files = [
        ChangedFile::Deleted { path: path("src/item") },
        ChangedFile::Added { path: path("src/item/child.rs") },
        ChangedFile::Modified { path: path("src/item-other.rs") },
    ];
    let page = Text::files(&"tree".parse::<ChangeId>().unwrap(), None, DiffView::Workspace, &uncounted(&files));
    expect![[r#"
        [Heading|tree][Muted| · uncommitted files]

        ◌ [Label|src/] => workspace:tree:src/item,src/item/child.rs,src/item-other.rs
        ├─○ [Deleted|item] => workspace:tree:src/item <cursor>
        ├─◌ [Label|item/] => workspace:tree:src/item/child.rs
        │ ╰─○ [Added|child.rs] => workspace:tree:src/item/child.rs
        ╰─○ [Modified|item-other.rs] => workspace:tree:src/item-other.rs
    "#]]
    .assert_eq(&markup(&page));
    expect!["[Fold { start: 2, end: 6 }, Fold { start: 4, end: 5 }]"].assert_eq(&format!("{:?}", page.folds));
}

#[test]
fn tabs_underline_showing_page_and_mute_empty_views() {
    let change = "change".parse::<ChangeId>().unwrap();
    let counts = TabCounts { diff: 12, review: 0, workspace: CheckedOut::Nowhere };
    let page = Text::change_tabs(&change, Some(DiffView::Diff), counts, Hints::Shown);
    expect![[r#"
        [Muted| ╭──────────┬─────────────┬──────────────┬───────────────╮]
        [Muted| │][>change:change| overview ][Muted|│][Heading>files:diff:change| [d] diff 12 ][Muted|│][Muted>files:review:change| [r] review 0 ][Muted|│][Muted>files:workspace:change| [w] workspace ][Muted|│]
        [Muted|─┴──────────┘             └──────────────┴───────────────┴─]
    "#]].assert_eq(&markup(&page));
    expect![[r#"
         ╭──────────┬─────────────┬──────────────┬───────────────╮
         │ overview │ [d] diff 12 │ [r] review 0 │ [w] workspace │
        ─┴──────────┘             └──────────────┴───────────────┴─
    "#]]
    .assert_eq(&page.to_string());
}

#[test]
fn tabs_are_named_with_the_lines_drawing_them() {
    let change = "change".parse::<ChangeId>().unwrap();
    let counts = TabCounts { diff: 1, review: 0, workspace: CheckedOut::Hidden };
    let mut page = Text::message("heading");
    page.append(Text::message("body"));
    page.insert(1, Text::change_tabs(&change, Some(DiffView::Diff), counts, Hints::Hidden));
    page.insert(0, Text::message("above"));
    let tabs = page.tabs.unwrap();
    expect!["2..=4: overview, diff 1 (showing), review 0 (muted)"].assert_eq(&format!(
        "{}..={}: {}",
        tabs.start,
        tabs.end,
        tabs.tabs
            .iter()
            .map(|tab| match (tab.showing, tab.muted) {
                (true, _) => format!("{} (showing)", tab.text),
                (false, true) => format!("{} (muted)", tab.text),
                (false, false) => tab.text.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    ));
}

#[test]
fn show_page_tab_is_overview() {
    let change = "change".parse::<ChangeId>().unwrap();
    let page =
        Text::change_tabs(&change, None, TabCounts { diff: 1, review: 1, workspace: CheckedOut::In(2) }, Hints::Shown);
    expect![[r#"
         ╭──────────┬────────────┬──────────────┬─────────────────╮
         │ overview │ [d] diff 1 │ [r] review 1 │ [w] workspace 2 │
        ─┘          └────────────┴──────────────┴─────────────────┴─
    "#]]
    .assert_eq(&page.to_string());
}

#[test]
fn hidden_workspaces_are_left_off_a_changes_pages() {
    let change = "change".parse::<ChangeId>().unwrap();
    let counts = TabCounts { diff: 1, review: 1, workspace: CheckedOut::Hidden };
    expect![[r#"
         ╭──────────┬────────────┬──────────────╮
         │ overview │ [d] diff 1 │ [r] review 1 │
        ─┘          └────────────┴──────────────┴─
    "#]]
    .assert_eq(&Text::change_tabs(&change, None, counts, Hints::Shown).to_string());
    let shown = Text::show(
        &change,
        &snapshot(None, None, &[], &[]),
        &Standing { workspace: CheckedOut::Hidden, ..standing() },
        Hints::Shown,
    );
    assert!(!shown.to_string().contains("Workspace"), "{shown}");
}

#[test]
fn hidden_hints_leave_keys_off_tabs() {
    let change = "change".parse::<ChangeId>().unwrap();
    let page = Text::change_tabs(
        &change,
        None,
        TabCounts { diff: 1, review: 1, workspace: CheckedOut::Nowhere },
        Hints::Hidden,
    );
    expect![[r#"
         ╭──────────┬────────┬──────────┬───────────╮
         │ overview │ diff 1 │ review 1 │ workspace │
        ─┘          └────────┴──────────┴───────────┴─
    "#]]
    .assert_eq(&page.to_string());
}

#[test]
fn show_page_next_step_links_changes_and_hints_keys_viewer_may_press() {
    let change = |id: &str| id.parse::<ChangeId>().unwrap();
    let identity = |id: &str| Identity(id.into());
    let steps = [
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
            let page = Text::show(
                &"parser".parse::<ChangeId>().unwrap(),
                &change,
                &Standing { next_step: Some(step.clone()), ..standing() },
                Hints::Shown,
            );
            let line = page
                .lines
                .into_iter()
                .find(|line| line.segments.first().is_some_and(|label| label.text == "Next step:"))
                .unwrap();
            let line = Text { lines: vec![line], ..Text::default() };
            out.push_str(&markup(&line));
        }
    }
    expect![[r#"
        owned by viewer:
        [Accent|Next step:] [Accent|add code]
        [Accent|Next step:] [Accent|resolve conflicts in a.txt, b.txt]
        [Accent|Next step:] [Shortcut|[^]] [Accent|resolve conflicts in] [ChangeId>change:lexer|lexer]
        [Accent|Next step:] [Shortcut|[!r]] [Accent|rebase onto] [ChangeId>change:lexer|lexer], [ChangeId>change:tokens|tokens]
        [Accent|Next step:] [Shortcut|[r]] [Accent|review by alice@example.com, bob@example.com]
        [Accent|Next step:] [Accent|review by bob@example.com]
        [Accent|Next step:] [Shortcut|[^]] [Accent|land parents] [ChangeId>change:lexer|lexer], [ChangeId>change:tokens|tokens]
        [Accent|Next step:] [Shortcut|[!l]] [Accent|land into] [ChangeId>change:lexer|lexer]
        owned by another:
        [Accent|Next step:] [Accent|add code]
        [Accent|Next step:] [Accent|resolve conflicts in a.txt, b.txt]
        [Accent|Next step:] [Shortcut|[^]] [Accent|resolve conflicts in] [ChangeId>change:lexer|lexer]
        [Accent|Next step:] [Accent|rebase onto] [ChangeId>change:lexer|lexer], [ChangeId>change:tokens|tokens]
        [Accent|Next step:] [Shortcut|[r]] [Accent|review by alice@example.com, bob@example.com]
        [Accent|Next step:] [Accent|review by bob@example.com]
        [Accent|Next step:] [Shortcut|[^]] [Accent|land parents] [ChangeId>change:lexer|lexer], [ChangeId>change:tokens|tokens]
        [Accent|Next step:] [Accent|land into] [ChangeId>change:lexer|lexer]
    "#]]
    .assert_eq(&out);
}

#[test]
fn crs_stand_out_when_they_ask_the_viewer() {
    let path = "src/lib.rs".parse().unwrap();
    let page = Text::show(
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
    let start = page.lines.iter().position(|line| line.segments.iter().any(|label| label.text == "CRs:")).unwrap();
    expect![[r#"
        [Label|CRs:]
        src/lib.rs:1:[Accent| // CR: asks owners] => line:parser:src/lib.rs:1
        src/lib.rs:3: // CR(alice@example.com for bob@example.com): asks bob => line:parser:src/lib.rs:3
        src/lib.rs:4:[Muted| // CR-soon: later] => line:parser:src/lib.rs:4

        [Muted|(no description)] => description:parser
    "#]]
    .assert_eq(&markup(&Text { lines: page.lines[start..].to_vec(), ..Text::default() }));
}

#[test]
fn hidden_next_step_hint_keeps_the_action_and_parent_link() {
    let page = Text::show(
        &"parser".parse::<ChangeId>().unwrap(),
        &snapshot(None, None, &["alice@example.com"], &["main"]),
        &Standing {
            workspace: CheckedOut::In("/repo/parser".into()),
            next_step: Some(NextStep::Rebase { parents: nebts!["main".parse().unwrap()] }),
            ..standing()
        },
        Hints::Hidden,
    );
    let line = page.lines.iter().find(|line| line.segments.first().is_some_and(|label| label.text == "Next step:"));
    expect![[r#"
        [Accent|Next step:] [Accent|rebase onto] [ChangeId>change:main|main]
    "#]]
    .assert_eq(&markup(&Text { lines: vec![line.unwrap().clone()], ..Text::default() }));
}

#[test]
fn inserted_page_moves_later_folds_and_cursor_down() {
    let fold = |start, end| Fold { start, end };
    let page = |lines: &[&str], folds, cursor| Text {
        lines: lines.iter().copied().map(Line::plain).collect(),
        folds,
        cursor,
        tabs: None,
    };
    let mut outer = page(&["heading", "files", "  a", "  b"], vec![fold(1, 3)], 2);
    outer.insert(1, page(&["tabs", "  hint"], vec![fold(0, 1)], 0));
    expect![[r#"
           heading
        ╭  tabs
        ╰    hint
        ╭  files
        │    a
        ╰    b
        cursor 4
    "#]]
    .assert_eq(&format!("{}cursor {}\n", super::with_folds(&outer, &outer.to_string()), outer.cursor));
}

#[test]
fn diff_folds_each_file_and_each_hunk() {
    let version = |text: &str| FileVersion { mode: EntryKind::Blob.into(), data: text.into() };
    let hunks = |before: Option<&str>, after: Option<&str>| {
        Hunks::new(before.map(version).as_ref(), after.map(version).as_ref())
    };
    let path = |p: &str| p.parse().unwrap();
    let numbered = (1..=20).map(|n| n.to_string() + "\n").collect::<String>();
    let files = [
        (
            ChangedFile::Modified { path: path("src/numbers.txt") },
            hunks(Some(&numbered), Some(&numbered.replace("\n2\n", "\ntwo\n").replace("20\n", "twenty"))),
        ),
        (ChangedFile::Added { path: path("new.txt") }, hunks(None, Some("new\n"))),
        (ChangedFile::Renamed { from: path("old.rs"), path: path("moved.rs") }, hunks(Some("same\n"), Some("same\n"))),
        (ChangedFile::Modified { path: path("image.png") }, hunks(Some("\0old"), Some("\0new"))),
    ];
    let page = Text::diff(&"change".parse::<ChangeId>().unwrap(), Some("Title"), DiffView::Review, &files);
    // Blank rows keep no margin, which formatting would strip from the snapshot.
    let folded: String =
        super::with_folds(&page, &markup(&page)).lines().flat_map(|line| [line.trim_end(), "\n"]).collect();
    expect![[r#"
            [Heading|Title][Muted| · unreviewed lines]
    
        ╭   [Modified|src/numbers.txt][Added| +2][Deleted| -2] => review:change:src/numbers.txt <cursor>
        │╭  [Muted|@@ -1,5 +1,5 @@]
        ││   1
        ││  [Deleted|-2]
        ││  [Added|+two]
        ││   3
        ││   4
        │╰   5
        │╭  [Muted|@@ -17,4 +17,4 @@]
        ││   17
        ││   18
        ││   19
        ││  [Deleted|-20]
        ││  [Added|+twenty]
        ╰╰  [Muted|\ No newline at end of file]
    
        ╭   [Added|new.txt][Added| +1] => review:change:new.txt
        │╭  [Muted|@@ -1,0 +1,1 @@]
        ╰╰  [Added|+new]
    
            [Renamed|moved.rs][Muted| ← moved from old.rs] => review:change:moved.rs
    
            [Modified|image.png][Muted| binary] => review:change:image.png
    "#]]
    .assert_eq(&folded);
    let empty = Text::diff(&"change".parse::<ChangeId>().unwrap(), None, DiffView::Diff, &[]);
    expect![[r#"
        [Heading|change][Muted| · changed lines]

        [Muted|no changed files] <cursor>
    "#]]
    .assert_eq(&markup(&empty));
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
    let at = ChangeAt { change: &change, land: Some(revision('c')) };
    let mut page = Text::land(&change, &landed);
    let counts = TabCounts { diff: 2, review: 0, workspace: CheckedOut::Hidden };
    page.insert(1, Text::change_tabs(at, None, counts, Hints::Shown));
    expect![[r#"
        [Heading|Add the lexer][Muted| · as landed]
        [Muted| ╭──────────┬────────────┬──────────────╮]
        [Muted| │][Heading>change:lexer@cccc| overview ][Muted|│][>files:diff:lexer@cccc| [d] diff 2 ][Muted|│][Muted>files:review:lexer@cccc| [r] review 0 ][Muted|│]
        [Muted|─┘          └────────────┴──────────────┴─]

        [Label|Id:] [ChangeId|lexer] => change:lexer
        [Label|Landed in:] [ChangeId>change:trunk|trunk]
        [Label|Landed at:] [Revision|cccccccccccccccccccccccccccccccccccccccc]
        [Label|Owners:] alice@example.com
        [Label|Endorsed by:] alice@example.com
        [Label|Tip:] [Revision|aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa]
        [Label|Bases:] [Revision|1111111111111111111111111111111111111111]

        Tokens first.
    "#]].assert_eq(&markup(&page));
}

#[test]
fn files_of_a_land_lead_to_their_diff_in_that_land() {
    let change = "lexer".parse::<ChangeId>().unwrap();
    let at = ChangeAt { change: &change, land: Some(revision('c')) };
    let files = [ChangedFile::Added { path: "src/lexer.rs".parse().unwrap() }];
    let page = Text::files(at, None, DiffView::Diff, &uncounted(&files));
    expect![[r#"
        [Heading|lexer][Muted| · changed files · as landed]

        ○ [Added|src/lexer.rs] => diff:lexer@cccc:src/lexer.rs <cursor>
    "#]]
    .assert_eq(&markup(&page));
}
