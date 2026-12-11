//! How a repository's config file is read.

use cabaret_types::SharedConfig;
use expect_test::{Expect, expect};

fn check(text: &str, expected: &Expect) { expected.assert_eq(&format!("{:?}\n", text.parse::<SharedConfig>())); }

#[test]
fn empty_file_holds_defaults() {
    check(
        "",
        &expect![[r#"
        Ok(SharedConfig { minimum_owners: 2 })
    "#]],
    );
    assert_eq!("".parse::<SharedConfig>().unwrap(), SharedConfig::default());
}

#[test]
fn minimum_owners_is_read() {
    check(
        "minimum-owners = 1\n",
        &expect![[r#"
        Ok(SharedConfig { minimum_owners: 1 })
    "#]],
    );
}

#[test]
fn zero_owners_is_refused() {
    check(
        "minimum-owners = 0\n",
        &expect![[r#"
        Err(TOML parse error at line 1, column 18
          |
        1 | minimum-owners = 0
          |                  ^
        invalid value: integer `0`, expected a nonzero usize
        )
    "#]],
    );
}

#[test]
fn unknown_setting_is_refused() {
    check(
        "minimum-owner = 1\n",
        &expect![[r#"
        Err(TOML parse error at line 1, column 1
          |
        1 | minimum-owner = 1
          | ^^^^^^^^^^^^^
        unknown field `minimum-owner`, expected `minimum-owners`
        )
    "#]],
    );
}
