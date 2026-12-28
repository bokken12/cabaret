//! How a `CODEOWNERS` file is read, and whom it has own a file.

use std::fmt::Write;

use cabaret_types::{Alternative, CodeOwners, Part};
use expect_test::{Expect, expect};

/// Who `file` has own each of `paths`.
fn check_owners(file: &str, paths: &[&str], expected: &Expect) {
    let owners: CodeOwners = file.parse().unwrap();
    let mut out = String::new();
    for path in paths {
        let demand = owners.of(&path.parse().unwrap());
        let parts = demand.iter().flat_map(|demand| &demand.0).flat_map(|Alternative(parts)| parts);
        let named = parts.map(|part| match part {
            Part::Person(person) => person.to_string(),
            Part::Role { count, role } => format!("{count} of {role}"),
        });
        let named = named.collect::<Vec<_>>();
        writeln!(out, "{path}: {}", if named.is_empty() { "nobody".to_owned() } else { named.join(" | ") }).unwrap();
    }
    expected.assert_eq(&out);
}

#[test]
fn owners_are_accounts_teams_and_emails() {
    check_owners(
        "# Who owns what\n\n  * @alice @acme/storage bob@example.com # any one\n",
        &["a.txt"],
        &expect![[r#"
            a.txt: github:alice | 1 of storage | bob@example.com
        "#]],
    );
}

#[test]
fn last_matching_rule_alone_owns() {
    check_owners(
        "* @alice\n/db/ @bob @carol\n/db/generated/\n*.md @dave\n",
        &["a.txt", "db/schema.sql", "db/generated/schema.sql", "db/generated/guide.md"],
        &expect![[r#"
            a.txt: github:alice
            db/schema.sql: github:bob | github:carol
            db/generated/schema.sql: nobody
            db/generated/guide.md: github:dave
        "#]],
    );
}

#[test]
fn patterns_match_as_on_github() {
    let paths = [
        "apps",
        "apps/a.js",
        "apps/deep/a.js",
        "docs/apps/a.txt",
        "docs/a.txt",
        "docs/deep/a.txt",
        "x/docs/a.txt",
        "my file.txt",
    ];
    let mut out = String::new();
    for pattern in [
        "*",
        "/*",
        "*.js",
        "apps",
        "apps/",
        "/apps",
        "/apps/",
        "docs/*",
        "/docs/**",
        "docs/deep",
        "**/apps",
        "/docs/**/a.txt",
        "my\\ file.txt",
    ] {
        let owners: CodeOwners = format!("{pattern} @alice").parse().unwrap();
        let owned = paths.iter().filter(|path| owners.of(&path.parse().unwrap()).is_some());
        writeln!(out, "{pattern}: {}", owned.copied().collect::<Vec<_>>().join(", ")).unwrap();
    }
    expect![[r#"
        *: apps, apps/a.js, apps/deep/a.js, docs/apps/a.txt, docs/a.txt, docs/deep/a.txt, x/docs/a.txt, my file.txt
        /*: apps, my file.txt
        *.js: apps/a.js, apps/deep/a.js
        apps: apps, apps/a.js, apps/deep/a.js, docs/apps/a.txt
        apps/: apps/a.js, apps/deep/a.js, docs/apps/a.txt
        /apps: apps, apps/a.js, apps/deep/a.js
        /apps/: apps/a.js, apps/deep/a.js
        docs/*: docs/a.txt
        /docs/**: docs/apps/a.txt, docs/a.txt, docs/deep/a.txt
        docs/deep: docs/deep/a.txt
        **/apps: apps, apps/a.js, apps/deep/a.js, docs/apps/a.txt
        /docs/**/a.txt: docs/apps/a.txt, docs/a.txt, docs/deep/a.txt
        my\ file.txt: my file.txt
    "#]]
    .assert_eq(&out);
}

#[test]
fn malformed_line_is_refused() {
    let mut out = String::new();
    for file in ["* @alice\n!a.txt @alice", "[Docs]", "[ab].txt @alice", "* alice", "* @", "* @acme/"] {
        writeln!(out, "{}", file.parse::<CodeOwners>().unwrap_err()).unwrap();
    }
    expect![[r#"
        line 2: "!a.txt" uses `!` or `[`, which CODEOWNERS does not support
        line 1: "[Docs]" uses `!` or `[`, which CODEOWNERS does not support
        line 1: "[ab].txt" uses `!` or `[`, which CODEOWNERS does not support
        line 1: "alice" is neither an account, a team nor an email
        line 1: "@" names no account
        line 1: "" cannot name a role
    "#]]
    .assert_eq(&out);
}
