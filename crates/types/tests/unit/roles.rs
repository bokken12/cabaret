//! How a role's file is read, and how roles naming roles come down to people.

use std::collections::BTreeMap;

use cabaret_types::{Role, RoleName, Roles};
use expect_test::{Expect, expect};

/// Each role over its people, or why `files`, as name and text, are refused.
fn check(files: &[(&str, &str)], expected: &Expect) {
    let declared: Result<BTreeMap<RoleName, Role>, String> =
        files.iter().map(|(name, text)| Ok((name.parse()?, text.parse()?))).collect();
    let roles = declared.map_err(Into::into).and_then(|declared| Roles::resolve(&declared));
    expected.assert_eq(&format!("{roles:#?}\n"));
}

#[test]
fn role_naming_role_holds_its_people() {
    check(
        &[
            ("storage", "# on call first\nalice@example.com\n\n  bob@example.com\n"),
            ("infra", "carol@example.com\nstorage\n"),
            ("everyone", "infra\nstorage\ndave@example.com\n"),
            ("nobody", ""),
            ("contractors", "github:erin\n"),
        ],
        &expect![[r#"
            Ok(
                Roles(
                    {
                        RoleName(
                            "contractors",
                        ): {
                            Identity(
                                "github:erin",
                            ),
                        },
                        RoleName(
                            "everyone",
                        ): {
                            Identity(
                                "alice@example.com",
                            ),
                            Identity(
                                "bob@example.com",
                            ),
                            Identity(
                                "carol@example.com",
                            ),
                            Identity(
                                "dave@example.com",
                            ),
                        },
                        RoleName(
                            "infra",
                        ): {
                            Identity(
                                "alice@example.com",
                            ),
                            Identity(
                                "bob@example.com",
                            ),
                            Identity(
                                "carol@example.com",
                            ),
                        },
                        RoleName(
                            "nobody",
                        ): {},
                        RoleName(
                            "storage",
                        ): {
                            Identity(
                                "alice@example.com",
                            ),
                            Identity(
                                "bob@example.com",
                            ),
                        },
                    },
                ),
            )
        "#]],
    );
}

#[test]
fn role_including_itself_is_refused() {
    check(
        &[("storage", "infra\n"), ("infra", "storage\n")],
        &expect![[r#"
        Err(
            infra includes itself,
        )
    "#]],
    );
}

#[test]
fn role_naming_missing_role_is_refused() {
    check(
        &[("storage", "alice@example.com\ninfra\n")],
        &expect![[r#"
        Err(
            storage names infra, which is not a role,
        )
    "#]],
    );
}

#[test]
fn malformed_member_is_refused() {
    check(
        &[("storage", "alice@example.com # lead\n")],
        &expect![[r#"
        Err(
            "alice@example.com # lead" is neither a person nor a role,
        )
    "#]],
    );
    check(
        &[("2fast", "alice@example.com\n")],
        &expect![[r#"
        Err(
            "2fast" cannot name a role,
        )
    "#]],
    );
}
