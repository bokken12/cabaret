//! How an obligations file is read, which files its rules apply to, and whom a demand asks.

use std::{collections::BTreeMap, fmt::Write};

use cabaret_types::{Demand, Identity, Obligations, RepoPath, Role, RoleName, Roles};
use expect_test::{Expect, expect};

#[test]
fn obligations_file_parses() {
    let obligations: Obligations = r#"
inherit = false

[[rule]]
files = ["**/*.sql", "schema/**"]
block = "1 of storage | 3 of infra & alice@example.com"
follow = "dave@example.com | github:erin"

[[rule]]
files = ["**"]
follow = "storage"
"#
    .parse()
    .unwrap();
    expect![[r#"
        Obligations {
            inherit: false,
            rules: [
                Rule {
                    files: [
                        Pathspec(
                            Pattern {
                                path: "**/*.sql",
                                signature: MagicSignature(
                                    0x0,
                                ),
                                search_mode: PathAwareGlob,
                                attributes: [],
                                nil: false,
                                prefix_len: 0,
                            },
                        ),
                        Pathspec(
                            Pattern {
                                path: "schema/**",
                                signature: MagicSignature(
                                    0x0,
                                ),
                                search_mode: PathAwareGlob,
                                attributes: [],
                                nil: false,
                                prefix_len: 0,
                            },
                        ),
                    ],
                    block: Some(
                        Demand(
                            [
                                Alternative(
                                    [
                                        Role {
                                            count: 1,
                                            role: RoleName(
                                                "storage",
                                            ),
                                        },
                                    ],
                                ),
                                Alternative(
                                    [
                                        Role {
                                            count: 3,
                                            role: RoleName(
                                                "infra",
                                            ),
                                        },
                                        Person(
                                            Identity(
                                                "alice@example.com",
                                            ),
                                        ),
                                    ],
                                ),
                            ],
                        ),
                    ),
                    follow: Some(
                        Demand(
                            [
                                Alternative(
                                    [
                                        Person(
                                            Identity(
                                                "dave@example.com",
                                            ),
                                        ),
                                    ],
                                ),
                                Alternative(
                                    [
                                        Person(
                                            Identity(
                                                "github:erin",
                                            ),
                                        ),
                                    ],
                                ),
                            ],
                        ),
                    ),
                },
                Rule {
                    files: [
                        Pathspec(
                            Pattern {
                                path: "**",
                                signature: MagicSignature(
                                    0x0,
                                ),
                                search_mode: PathAwareGlob,
                                attributes: [],
                                nil: false,
                                prefix_len: 0,
                            },
                        ),
                    ],
                    block: None,
                    follow: Some(
                        Demand(
                            [
                                Alternative(
                                    [
                                        Role {
                                            count: 1,
                                            role: RoleName(
                                                "storage",
                                            ),
                                        },
                                    ],
                                ),
                            ],
                        ),
                    ),
                },
            ],
        }
    "#]]
    .assert_eq(&format!("{obligations:#?}\n"));
}

#[test]
fn obligations_file_inherits_unless_told_otherwise() {
    let obligations: Obligations = "".parse().unwrap();
    expect![[r#"
        Obligations { inherit: true, rules: [] }
    "#]]
    .assert_eq(&format!("{obligations:?}\n"));
}

/// Why each of `files` is refused.
fn check_refused(files: &[&str], expected: &Expect) {
    let mut out = String::new();
    for file in files {
        writeln!(out, "{:?}", file.parse::<Obligations>().unwrap_err()).unwrap();
    }
    expected.assert_eq(&out);
}

#[test]
fn malformed_obligations_file_is_refused() {
    check_refused(
        &[
            "inherits = false",
            "[[rule]]\nfiles = [\"**\"]",
            "[[rule]]\nfiles = []\nfollow = \"storage\"",
            "[[rule]]\nfiles = [\"**\"]\nfollow = \"storage\"\nafter = \"3d\"",
            "[[rule]]\nfiles = [\"**\"]\nblock = \"0 of storage\"",
            "[[rule]]\nfiles = [\"**\"]\nblock = \"2 of alice@example.com\"",
            "[[rule]]\nfiles = [\"**\"]\nblock = \"storage |\"",
            "[[rule]]\nfiles = [\"**\"]\nblock = \"(storage | infra) & alice@example.com\"",
            "[[rule]]\nfiles = [\"**\"]\nblock = \"2 of github:alice\"",
        ],
        &expect![[r#"
            TOML parse error at line 1, column 1
              |
            1 | inherits = false
              | ^^^^^^^^
            unknown field `inherits`, expected `inherit` or `rule`

            TOML parse error at line 1, column 1
              |
            1 | [[rule]]
              | ^^^^^^^^
            the rule for ["**"] asks for no review

            TOML parse error at line 1, column 1
              |
            1 | [[rule]]
              | ^^^^^^^^
            a rule names no files

            TOML parse error at line 4, column 1
              |
            4 | after = "3d"
              | ^^^^^
            unknown field `after`, expected one of `files`, `block`, `follow`

            TOML parse error at line 3, column 9
              |
            3 | block = "0 of storage"
              |         ^^^^^^^^^^^^^^
            "0" is not a number of reviewers

            TOML parse error at line 3, column 9
              |
            3 | block = "2 of alice@example.com"
              |         ^^^^^^^^^^^^^^^^^^^^^^^^
            "alice@example.com" cannot name a role

            TOML parse error at line 3, column 9
              |
            3 | block = "storage |"
              |         ^^^^^^^^^^^
            "" is neither a person, a role, nor `N of` a role

            TOML parse error at line 3, column 9
              |
            3 | block = "(storage | infra) & alice@example.com"
              |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
            "(storage" cannot name a role

            TOML parse error at line 3, column 9
              |
            3 | block = "2 of github:alice"
              |         ^^^^^^^^^^^^^^^^^^^
            "github:alice" cannot name a role

        "#]],
    );
}

#[test]
fn rule_applies_from_its_directory() {
    let obligations: Obligations = r#"
[[rule]]
files = ["*.sql", "schema/**", "deep/**/*.rs"]
follow = "storage"
"#
    .parse()
    .unwrap();
    let rule = &obligations.rules[0];
    let db: RepoPath = "db".parse().unwrap();
    let mut out = String::new();
    for directory in [None, Some(&db)] {
        for path in ["a.sql", "db/a.sql", "db/sub/a.sql", "db/schema/x/y.txt", "db/deep/lib.rs", "db/deep/a/b/lib.rs"] {
            let applies = rule.applies_to(directory, &path.parse().unwrap()).unwrap();
            writeln!(out, "{directory:?} {path}: {applies}").unwrap();
        }
    }
    expect![[r#"
        None a.sql: true
        None db/a.sql: false
        None db/sub/a.sql: false
        None db/schema/x/y.txt: false
        None db/deep/lib.rs: false
        None db/deep/a/b/lib.rs: false
        Some("db") a.sql: false
        Some("db") db/a.sql: true
        Some("db") db/sub/a.sql: false
        Some("db") db/schema/x/y.txt: true
        Some("db") db/deep/lib.rs: true
        Some("db") db/deep/a/b/lib.rs: true
    "#]]
    .assert_eq(&out);
}

/// Whom `demand` still asks after each of `reviewed`, one more of them having reviewed each time.
fn check_asked(demand: &str, reviewed: &[&str], expected: &Expect) {
    let role = |name: &str, text: &str| (name.parse::<RoleName>().unwrap(), text.parse::<Role>().unwrap());
    let roles = Roles::resolve(&BTreeMap::from([
        role("storage", "alice@example.com\nbob@example.com\n"),
        role("infra", "carol@example.com\ndave@example.com\nerin@example.com\n"),
    ]))
    .unwrap();
    let demand: Demand = demand.parse().unwrap();
    let mut out = String::new();
    for count in 0..=reviewed.len() {
        let reviewed = reviewed[..count].iter().map(|reviewer| Identity((*reviewer).to_owned())).collect();
        match demand.asked(&roles, &reviewed) {
            Ok(None) => writeln!(out, "{count}: met"),
            Ok(Some(asked)) => {
                writeln!(out, "{count}: {}", asked.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "))
            }
            Err(error) => writeln!(out, "{count}: {error:?}"),
        }
        .unwrap();
    }
    expected.assert_eq(&out);
}

#[test]
fn one_of_role_asks_every_member_until_one_reviews() {
    check_asked(
        "storage",
        &["carol@example.com", "bob@example.com"],
        &expect![[r#"
        0: alice@example.com bob@example.com
        1: alice@example.com bob@example.com
        2: met
    "#]],
    );
}

#[test]
fn either_is_met_by_one_side() {
    check_asked(
        "1 of storage | 2 of infra",
        &["carol@example.com", "dave@example.com"],
        &expect![[r#"
            0: alice@example.com bob@example.com carol@example.com dave@example.com erin@example.com
            1: alice@example.com bob@example.com dave@example.com erin@example.com
            2: met
        "#]],
    );
}

#[test]
fn both_asks_whoever_is_left_on_each_side() {
    check_asked(
        "2 of infra & frank@example.com | storage & frank@example.com",
        &["carol@example.com", "frank@example.com", "alice@example.com"],
        &expect![[r#"
            0: alice@example.com bob@example.com carol@example.com dave@example.com erin@example.com frank@example.com
            1: alice@example.com bob@example.com dave@example.com erin@example.com frank@example.com
            2: alice@example.com bob@example.com dave@example.com erin@example.com
            3: met
        "#]],
    );
}

#[test]
fn demand_beyond_its_role_is_refused() {
    check_asked(
        "3 of storage",
        &[],
        &expect![[r#"
        0: 3 of storage asks for more than its 2 members
    "#]],
    );
    check_asked(
        "auditors",
        &[],
        &expect![[r#"
        0: no role is named auditors
    "#]],
    );
}
