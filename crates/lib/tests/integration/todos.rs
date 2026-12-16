//! The `TODO`s a change adds, found by searching its diff.

use std::fmt::Write;

use cabaret_lib::Todo;
use expect_test::expect;

use super::fixture::{Fixture, alice, id};

/// `change` makes `edits` on top of a parent `main` holding `files`.
fn todos(files: &[(&str, &str)], edits: &[(&str, &str)]) -> String {
    let fixture = Fixture::new();
    fixture.root("main", files);
    fixture.create("change", "main", &alice());
    fixture.commit("change", edits);
    let mut out = String::new();
    for Todo { path, line, text } in fixture.cabaret.todos(&id("change")).unwrap() {
        writeln!(out, "{path}:{line}: {text}").unwrap();
    }
    out
}

#[test]
fn only_those_on_added_lines() {
    expect![[r#"
        file.rs:3: // TODO: new
        new.rs:2: // TODO(alice): in a new file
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
fn only_as_a_word_of_its_own() {
    expect![[r#"
        file.md:1: TODO
        file.md:2: a `TODO` in prose
        file.md:3: TODO(alice): named
    "#]]
    .assert_eq(&todos(
        &[],
        &[(
            "file.md",
            "TODO\na `TODO` in prose\nTODO(alice): named\nTODO-someday(alice): put off\nTODOs\nMASTODON\ntodo!()\n",
        )],
    ));
}

#[test]
fn none_in_binary_or_deleted_files() {
    let fixture = Fixture::new();
    fixture.root("main", &[("old.rs", "// TODO: going\n")]);
    fixture.create("change", "main", &alice());
    fixture.commit("change", &[("binary", "TODO\0")]);
    fixture.remove("change", &["old.rs"]);
    assert_eq!(fixture.cabaret.todos(&id("change")).unwrap(), []);
}
