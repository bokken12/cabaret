//! The `TODO`s a change adds or has, found by searching its diff or its files.

use std::fmt::Write;

use cabaret_lib::Todo;
use expect_test::expect;

use super::fixture::{Fixture, alice, id};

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
    for Todo { path, line, kind, text } in todos {
        writeln!(out, "{path}:{line}: {kind:?}: {text}").unwrap();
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
        file.rs:3: Now: // TODO: new
        new.rs:2: Now: // TODO(alice): in a new file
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
        file.md:1: Now: TODO
        file.md:2: Now: a `TODO` in prose
        file.md:3: Now: TODO(alice): named
        file.md:4: Someday: TODO-someday(alice): put off
        file.md:5: Soon: // TODO-soon: next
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
        dir/old.rs:1: Someday: // TODO-someday(alice): old
        new.rs:2: Soon: // TODO-soon: new
    "#]]
    .assert_eq(&render(fixture.cabaret.tree_todos(&id("change")).unwrap()));
}
