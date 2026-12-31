//! The `CR`s a change adds or has, found by searching its diff or its files.

use std::{collections::BTreeSet, fmt::Write, fs, path::Path};

use cabaret_lib::{Asked, ChangeAt, Cr, Identity, safeguard::SafeguardKind};
use expect_test::expect;
use nonempty_collections::nebts;

use super::{
    fixture::{Fixture, alice, bob, carol, id},
    view_diff::edited,
};

fn render(crs: Vec<Cr>) -> String {
    let mut out = String::new();
    for Cr { path, line, kind, asked, text, .. } in crs {
        let asked = match asked {
            Asked::Owners => "owners".to_owned(),
            Asked::People(people) => people.iter().map(Identity::to_string).collect::<Vec<_>>().join(", "),
        };
        writeln!(out, "{path}:{line}: {kind:?} asking {asked}: {text}").unwrap();
    }
    out
}

/// Those `change` adds by making `edits`.
fn crs(files: &[(&str, &str)], edits: &[(&str, &str)]) -> String {
    render(edited(files, edits).cabaret.added_crs(&id("change")).unwrap())
}

#[test]
fn added_only_on_added_lines() {
    expect![[r#"
        file.rs:3: Now asking owners: // CR: new
        new.rs:2: Now asking owners: // CR(alice): in a new file
    "#]]
    .assert_eq(&crs(
        &[("file.rs", "// CR: old\nfn f() {}\n"), ("untouched.rs", "// CR: elsewhere\n")],
        &[
            ("file.rs", "// CR: old\nfn f() {}\n    // CR: new\n"),
            ("new.rs", "fn g() {}\n// CR(alice): in a new file\n"),
        ],
    ));
}

#[test]
fn found_once_until_the_base_or_tip_moves() {
    let fixture = Fixture::new();
    fixture.root("main", &[]);
    fixture.create("parent", "main", &alice());
    fixture.commit("parent", &[("parent.txt", "CR: of the parent\n")]);
    fixture.create("change", "parent", &alice());
    fixture.commit("change", &[("file.txt", "CR: first\n")]);
    let added = || render(fixture.cabaret.added_crs(&id("change")).unwrap());
    let first = added();
    expect![[r#"
        file.txt:1: Now asking owners: CR: first
    "#]]
    .assert_eq(&first);

    let [kept] = &fs::read_dir(Path::new(&fixture.repo_dir()).join("cabaret/crs-v2"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one change was searched")
    };
    let text = fs::read_to_string(kept).unwrap();
    fs::write(kept, text.replace("first", "kept")).unwrap();
    expect![[r#"
        file.txt:1: Now asking owners: CR: kept
    "#]]
    .assert_eq(&added());
    fs::write(kept, &text[..text.len() / 2]).unwrap();
    assert_eq!(added(), first);

    fixture
        .cabaret
        .set_parents(&id("change"), &nebts![id("main")], &BTreeSet::from([SafeguardKind::BaseMoves]))
        .unwrap();
    expect![[r#"
        file.txt:1: Now asking owners: CR: first
        parent.txt:1: Now asking owners: CR: of the parent
    "#]]
    .assert_eq(&added());
    fixture.commit("change", &[("file.txt", "f();\n")]);
    expect![[r#"
        parent.txt:1: Now asking owners: CR: of the parent
    "#]]
    .assert_eq(&added());
}

#[test]
fn saved_ones_need_no_commit() {
    let fixture = Fixture::new();
    fixture.root("main", &[("base.rs", "// CR: of the base\n")]);
    fixture.create("change", "main", &alice());
    fixture.commit("change", &[("resolved.rs", "// CR: resolved\n"), ("shifted.rs", "// CR: shifted\n")]);
    fixture.checkout("change");
    fixture.write("resolved.rs", "f();\n");
    fixture.write("shifted.rs", "f();\n// CR: shifted\n");
    fixture.write("untracked.rs", "// CR: untracked\n");
    expect![[r#"
        shifted.rs:2: Now asking owners: // CR: shifted
        untracked.rs:1: Now asking owners: // CR: untracked
    "#]]
    .assert_eq(&render(fixture.cabaret.saved_crs(&id("change")).unwrap()));
}

#[test]
fn marker_spans_the_word_with_its_suffix_and_names() {
    let marked = |line: &str| {
        let fixture = edited(&[], &[("file", line)]);
        let [cr] = &fixture.cabaret.added_crs(&id("change")).unwrap()[..] else { panic!("one is added") };
        let units: Vec<u16> = line.encode_utf16().collect();
        String::from_utf16(&units[cr.marker.start as usize..cr.marker.end as usize]).unwrap()
    };
    expect![[r#"
        CR
        CR-soon(alice@example.com for bob@example.com)
        XCR(alice@example.com)
        CR"#]]
    .assert_eq(
        &[
            "  // CR: bare",
            "\"é𝄞\"; // CR-soon(alice@example.com for bob@example.com): after wide characters",
            "// XCR(alice@example.com) done",
            "// CR(unclosed",
        ]
        .map(marked)
        .join("\n"),
    );
}

#[test]
fn added_none_by_moving_those_of_the_base() {
    expect![[""]].assert_eq(&crs(
        &[
            ("indented.rs", "one();\n// CR: indented\ntwo();\n"),
            ("swapped.rs", "one();\n// CR: swapped\ntwo();\n"),
            ("from.rs", "one();\n// CR: to another file\ntwo();\n"),
        ],
        &[
            ("indented.rs", "if x {\n    one();\n    // CR: indented\n    two();\n}\n"),
            ("swapped.rs", "two();\n// CR: swapped\none();\n"),
            ("from.rs", "one();\ntwo();\n"),
            ("to.rs", "three();\n    // CR: to another file\n"),
        ],
    ));
}

#[test]
fn added_by_copying_or_rewording_those_of_the_base() {
    expect![[r#"
        copied.rs:3: Now asking owners: // CR: copied
        moved_twice.rs:2: Now asking owners: // CR: moved
        reworded.rs:1: Now asking owners: // CR: precise
    "#]]
    .assert_eq(&crs(
        &[("copied.rs", "// CR: copied\n"), ("moved.rs", "// CR: moved\n"), ("reworded.rs", "// CR: vague\n")],
        &[
            ("copied.rs", "// CR: copied\nf();\n// CR: copied\n"),
            ("moved.rs", "f();\n"),
            ("moved_twice.rs", "// CR: moved\n// CR: moved\n"),
            ("reworded.rs", "// CR: precise\n"),
        ],
    ));
}

#[test]
fn kind_from_a_word_of_its_own() {
    expect![[r#"
        file.md:3: Now asking owners: CR(alice): named
        file.md:4: Someday asking owners: CR-someday(alice): put off
        file.md:5: Soon asking owners: - CR-soon: next
    "#]]
    .assert_eq(&crs(
        &[],
        &[(
            "file.md",
            "CR\na `CR` in prose\nCR(alice): named\nCR-someday(alice): put off\n- CR-soon: next\nCR-later\nCR-somedays\nCRs\nSCRAP\ncr!()\n",
        )],
    ));
}

#[test]
fn found_only_where_a_comment_opens() {
    expect![[r#"
        comments:1: Now asking owners: f(); // CR: trailing
        comments:2: Now asking owners: /// CR: documentation
        comments:3: Now asking owners: //! CR: inner documentation
        comments:4: Now asking owners: //CR: unspaced
        comments:5: Now asking owners: x = 1  # CR: hash
        comments:6: Now asking owners: /* CR: block */
        comments:7: Now asking owners: /** CR: documentation block
        comments:8: Now asking owners: * CR: within a block
        comments:9: Now asking owners: (* CR: ocaml *)
        comments:10: Now asking owners: <!-- CR: markup -->
        comments:11: Now asking owners: -- CR: dashes
        comments:12: Now asking owners: ;; CR: lisp
        comments:13: Now asking owners: ; CR: assembly
        comments:14: Now asking owners: % CR: latex
        prose.md:1: Now asking owners: CR: at the start
        prose.md:2: Now asking owners: - CR(alice): listed
    "#]]
    .assert_eq(&crs(
        &[],
        &[
            (
                "code",
                "\
const CR: u8 = 13;
let eol = (CR, LF);
    CR: 13,
CR = 13
  CR(eol);
a = b * CR;
/// ends lines with a `CR` or
// see the CR: above
\"CR: quoted\"
",
            ),
            (
                "comments",
                "\
f(); // CR: trailing
    /// CR: documentation
//! CR: inner documentation
//CR: unspaced
x = 1  # CR: hash
/* CR: block */
/** CR: documentation block
 * CR: within a block
(* CR: ocaml *)
<!-- CR: markup -->
-- CR: dashes
;; CR: lisp
; CR: assembly
% CR: latex
// CR unmarked
",
            ),
            ("prose.md", "CR: at the start\n- CR(alice): listed\n# CR-soon\nCR, then LF\nin a `CR: `\n"),
        ],
    ));
}

#[test]
fn found_only_in_comments_of_the_files_language() {
    expect![[""]].assert_eq(&crs(
        &[],
        &[
            ("a.md", "```\n// CR(alice): an example\n```\n# CR: heading\n"),
            (
                "a.ts",
                "write(\"first\\n// CR: second\\n\");\nwrite('it\\'s // CR: single');\nwrite(`// CR: template`);\n# CR: hash\nCR: 13,\n- CR: listed\n",
            ),
            ("a.py", "x = '# CR: string'\ny = \"\"\"# CR: docstring\"\"\"\nz = a // CR(b)\n"),
            ("a.rs", "f(\"// CR: one\\n// CR: two\");\n#CR: hash\n"),
        ],
    ));
}

#[test]
fn found_after_quotes_that_open_no_string() {
    let edits = [
        ("a.py", "x = \"#\"  # CR: don't\n"),
        ("a.rs", "fn f<'a>(x: &'a str) {} // CR: isn't\nf('\"'); // CR: say \"so\"\n"),
        ("a.ts", "f(\"//\"); // CR: say \"so\"\n  end of a string`); // CR: after\n<p>don't</p> {/* CR: isn't */}\n"),
        ("a.yaml", "note: don't # CR: isn't\n"),
    ];
    let found = edited(&[], &edits).cabaret.added_crs(&id("change")).unwrap();
    let lines: Vec<_> = found.iter().map(|cr| format!("{}:{}", cr.path, cr.line)).collect();
    expect![[r#"
        a.py:1
        a.rs:1
        a.rs:2
        a.ts:1
        a.ts:2
        a.ts:3
        a.yaml:1"#]]
    .assert_eq(&lines.join("\n"));
}

#[test]
fn added_none_in_binary_or_deleted_files() {
    let fixture = Fixture::new();
    fixture.root("main", &[("old.rs", "// CR: going\n")]);
    fixture.create("change", "main", &alice());
    fixture.commit("change", &[("binary", "CR\0")]);
    fixture.remove("change", &["old.rs"]);
    assert_eq!(fixture.cabaret.added_crs(&id("change")).unwrap(), []);
}

#[test]
fn tree_has_those_of_every_file_at_the_tip() {
    let fixture = edited(
        &[("dir/old.rs", "// CR-someday(alice): old\n"), ("gone.rs", "// CR: gone\n"), ("binary", "CR\0")],
        &[("dir/old.rs", "// CR-someday(alice): old\nfn f() {}\n"), ("new.rs", "\n// CR-soon: new\n")],
    );
    fixture.remove("change", &["gone.rs"]);
    expect![[r#"
        dir/old.rs:1: Someday asking owners: // CR-someday(alice): old
        new.rs:2: Soon asking owners: // CR-soon: new
    "#]]
    .assert_eq(&render(fixture.cabaret.tree_crs(&id("change")).unwrap()));
}

#[test]
fn asked_from_parentheses_after_the_word() {
    expect![[r#"
        file.md:1: Now asking owners: CR(alice@example.com): signed
        file.md:2: Someday asking github:bob: - CR-someday(alice@example.com for github:bob) put off
        file.md:4: Now asking owners: CR(): no one
        file.md:5: Now asking owners: CR(unclosed for bob@example.com
        file.md:6: Now asking owners: CR: later (alice@example.com for bob@example.com)
        file.md:7: Now asking alice@example.com: XCR(alice@example.com): back to its author
        file.md:8: Soon asking alice@example.com: XCR-soon(alice@example.com for bob@example.com): back
    "#]].assert_eq(&crs(
        &[],
        &[(
            "file.md",
            "CR(alice@example.com): signed\n- CR-someday(alice@example.com for github:bob) put off\nCR (alice@example.com for bob@example.com): apart\nCR(): no one\nCR(unclosed for bob@example.com\nCR: later (alice@example.com for bob@example.com)\nXCR(alice@example.com): back to its author\nXCR-soon(alice@example.com for bob@example.com): back\nXCR: unsigned\nXCR() CR: after\nAXCR(alice@example.com)\n",
        )],
    ));
}

#[test]
fn asks_whom_it_names_or_else_the_owners() {
    let fixture = edited(
        &[],
        &[(
            "file.rs",
            "// CR: bare\n// CR(carol@example.com): signed\n// CR(alice@example.com for bob@example.com): bob's\n// XCR(carol@example.com): carol's\n",
        )],
    );
    let owners = fixture.snapshot("change").owners;
    let asked = |viewer| {
        let mut crs = fixture.cabaret.added_crs(&id("change")).unwrap();
        crs.retain(|cr| cr.asks(&viewer, &owners));
        render(crs)
    };
    expect![[r#"
        file.rs:1: Now asking owners: // CR: bare
        file.rs:2: Now asking owners: // CR(carol@example.com): signed
    "#]]
    .assert_eq(&asked(alice()));
    expect![[r#"
        file.rs:3: Now asking bob@example.com: // CR(alice@example.com for bob@example.com): bob's
    "#]]
    .assert_eq(&asked(bob()));
    expect![[r#"
        file.rs:4: Now asking carol@example.com: // XCR(carol@example.com): carol's
    "#]]
    .assert_eq(&asked(carol()));
}

#[test]
fn a_role_names_everyone_in_it() {
    let roles = [(".cabaret/roles/al", "alice@example.com\n"), (".cabaret/roles/team", "al\nbob@example.com\n")];
    let fixture = edited(
        &roles,
        &[(
            "file.rs",
            "// CR(al): signed\n// CR(al for team): the team's\n// XCR(al): alice's\n// XCR(nobody): no role\n",
        )],
    );
    let crs = fixture.cabaret.added_crs(&id("change")).unwrap();
    let owners = fixture.snapshot("change").owners;
    let awaited: Vec<_> = crs.iter().filter(|cr| cr.awaited_by(&alice(), &BTreeSet::new())).cloned().collect();
    assert!(crs.iter().all(|cr| !cr.asks(&carol(), &owners)));
    expect![[r#"
        file.rs:1: Now asking owners: // CR(al): signed
        file.rs:2: Now asking alice@example.com, bob@example.com: // CR(al for team): the team's
        file.rs:3: Now asking alice@example.com: // XCR(al): alice's
        file.rs:4: Now asking nobody: // XCR(nobody): no role
    "#]]
    .assert_eq(&render(crs));
    expect![[r#"
        file.rs:1: Now asking owners: // CR(al): signed
    "#]]
    .assert_eq(&render(awaited));
}

/// Roles that cannot be read are for the change's obligations to report.
#[test]
fn a_broken_role_names_nobody() {
    let edits = [(".cabaret/roles/al", "not a member\n"), ("file.rs", "// XCR(al): alice's\n")];
    expect![[r#"
        file.rs:1: Now asking al: // XCR(al): alice's
    "#]]
    .assert_eq(&crs(&[], &edits));
}

#[test]
fn a_change_details_only_those_to_fix_before_it_lands() {
    let edits = [("file.rs", "// CR: now\n// XCR(bob@example.com): done\n// CR-soon: next\n// CR-someday: later\n")];
    let change = id("change");
    let detail = edited(&[], &edits).cabaret.detail(ChangeAt { change: &change, land: None }).unwrap();
    let texts: Vec<String> = detail.now.unwrap().crs.into_iter().map(|cr| cr.text).collect();
    expect![[r#"
        // CR: now
        // XCR(bob@example.com): done"#]]
    .assert_eq(&texts.join("\n"));
}
