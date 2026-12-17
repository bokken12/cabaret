//! The `TODO`s a change adds or has, found by searching its diff or its files.

use std::fmt::Write;

use cabaret_lib::{Asked, Todo};
use expect_test::expect;

use super::fixture::{Fixture, alice, bob, carol, id};

/// `change` makes `edits` on top of a parent `main` holding `files`.
fn edited(files: &[(&str, &str)], edits: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    fixture.root("main", files);
    fixture.create("change", "main", &alice());
    fixture.commit("change", edits);
    fixture
}

fn render(todos: Vec<Todo>) -> String {
    let mut out = String::new();
    for Todo { path, line, kind, author: _, asked, text } in todos {
        let asked = match asked {
            Asked::Owners => "owners".to_owned(),
            Asked::Identity(identity) => identity.to_string(),
        };
        writeln!(out, "{path}:{line}: {kind:?} asking {asked}: {text}").unwrap();
    }
    out
}

/// Those `change` adds by making `edits`.
fn todos(files: &[(&str, &str)], edits: &[(&str, &str)]) -> String {
    render(edited(files, edits).cabaret.added_todos(&id("change")).unwrap())
}

#[test]
fn added_only_on_added_lines() {
    expect![[r#"
        file.rs:3: Now asking owners: // TODO: new
        new.rs:2: Now asking owners: // TODO(alice): in a new file
    "#]]
    .assert_eq(&todos(
        &[("file.rs", "// TODO: old\nfn f() {}\n"), ("untouched.rs", "// TODO: elsewhere\n")],
        &[
            ("file.rs", "// TODO: old\nfn f() {}\n    // TODO: new\n"),
            ("new.rs", "fn g() {}\n// TODO(alice): in a new file\n"),
        ],
    ));
}

#[test]
fn kind_from_a_word_of_its_own() {
    expect![[r#"
        file.md:1: Now asking owners: TODO
        file.md:2: Now asking owners: a `TODO` in prose
        file.md:3: Now asking owners: TODO(alice): named
        file.md:4: Someday asking owners: TODO-someday(alice): put off
        file.md:5: Soon asking owners: // TODO-soon: next
    "#]]
    .assert_eq(&todos(
        &[],
        &[(
            "file.md",
            "TODO\na `TODO` in prose\nTODO(alice): named\nTODO-someday(alice): put off\n// TODO-soon: next\nTODO-later\nTODO-somedays\nTODOs\nMASTODON\ntodo!()\n",
        )],
    ));
}

#[test]
fn added_none_in_binary_or_deleted_files() {
    let fixture = Fixture::new();
    fixture.root("main", &[("old.rs", "// TODO: going\n")]);
    fixture.create("change", "main", &alice());
    fixture.commit("change", &[("binary", "TODO\0")]);
    fixture.remove("change", &["old.rs"]);
    assert_eq!(fixture.cabaret.added_todos(&id("change")).unwrap(), []);
}

#[test]
fn tree_has_those_of_every_file_at_the_tip() {
    let fixture = edited(
        &[("dir/old.rs", "// TODO-someday(alice): old\n"), ("gone.rs", "// TODO: gone\n"), ("binary", "TODO\0")],
        &[("dir/old.rs", "// TODO-someday(alice): old\nfn f() {}\n"), ("new.rs", "\n// TODO-soon: new\n")],
    );
    fixture.remove("change", &["gone.rs"]);
    expect![[r#"
        dir/old.rs:1: Someday asking owners: // TODO-someday(alice): old
        new.rs:2: Soon asking owners: // TODO-soon: new
    "#]]
    .assert_eq(&render(fixture.cabaret.tree_todos(&id("change")).unwrap()));
}

#[test]
fn asked_from_parentheses_after_the_word() {
    expect![[r#"
        file.md:1: Now asking owners: TODO(alice@example.com): signed
        file.md:2: Someday asking github:bob: // TODO-someday(alice@example.com for github:bob) put off
        file.md:3: Now asking owners: TODO (alice@example.com for bob@example.com): apart
        file.md:4: Now asking owners: TODO(): no one
        file.md:5: Now asking owners: TODO(unclosed for bob@example.com
        file.md:6: Now asking owners: TODO: later (alice@example.com for bob@example.com)
        file.md:7: Now asking alice@example.com: DONE(alice@example.com): back to its author
        file.md:8: Soon asking alice@example.com: DONE-soon(alice@example.com for bob@example.com): back
        file.md:10: Now asking owners: DONE() TODO: after
    "#]].assert_eq(&todos(
        &[],
        &[(
            "file.md",
            "TODO(alice@example.com): signed\n// TODO-someday(alice@example.com for github:bob) put off\nTODO (alice@example.com for bob@example.com): apart\nTODO(): no one\nTODO(unclosed for bob@example.com\nTODO: later (alice@example.com for bob@example.com)\nDONE(alice@example.com): back to its author\nDONE-soon(alice@example.com for bob@example.com): back\nDONE: unsigned\nDONE() TODO: after\nUNDONE(alice@example.com)\n",
        )],
    ));
}

#[test]
fn asks_whom_it_names_or_else_the_owners() {
    let fixture = edited(
        &[],
        &[(
            "file.rs",
            "// TODO: bare\n// TODO(carol@example.com): signed\n// TODO(alice@example.com for bob@example.com): bob's\n// DONE(carol@example.com): carol's\n",
        )],
    );
    let owners = fixture.snapshot("change").owners;
    let asked = |viewer| {
        let mut todos = fixture.cabaret.added_todos(&id("change")).unwrap();
        todos.retain(|todo| todo.asks(&viewer, &owners));
        render(todos)
    };
    expect![[r#"
        file.rs:1: Now asking owners: // TODO: bare
        file.rs:2: Now asking owners: // TODO(carol@example.com): signed
    "#]]
    .assert_eq(&asked(alice()));
    expect![[r#"
        file.rs:3: Now asking bob@example.com: // TODO(alice@example.com for bob@example.com): bob's
    "#]]
    .assert_eq(&asked(bob()));
    expect![[r#"
        file.rs:4: Now asking carol@example.com: // DONE(carol@example.com): carol's
    "#]]
    .assert_eq(&asked(carol()));
}
