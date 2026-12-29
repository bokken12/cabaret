//! How a repository's config file is read.

use cabaret_types::SharedConfig;
use expect_test::{Expect, expect};

fn check(text: &str, expected: &Expect) { expected.assert_eq(&format!("{:?}\n", text.parse::<SharedConfig>())); }

#[test]
fn empty_file_holds_defaults() {
    check(
        "",
        &expect![[r#"
            Ok(SharedConfig { minimum_owners: 2, quiet_days: 30, delete_archived_after_days: Never })
        "#]],
    );
    assert_eq!("".parse::<SharedConfig>().unwrap(), SharedConfig::default());
}

#[test]
fn minimum_owners_is_read() {
    check(
        "minimum-owners = 1\n",
        &expect![[r#"
            Ok(SharedConfig { minimum_owners: 1, quiet_days: 30, delete_archived_after_days: Never })
        "#]],
    );
}

#[test]
fn quiet_days_are_read() {
    check(
        "quiet-days = 0\n",
        &expect![[r#"
            Ok(SharedConfig { minimum_owners: 2, quiet_days: 0, delete_archived_after_days: Never })
        "#]],
    );
}

#[test]
fn days_until_deletion_are_read() {
    check(
        "delete-archived-after-days = 90\n",
        &expect![[r#"
        Ok(SharedConfig { minimum_owners: 2, quiet_days: 30, delete_archived_after_days: Days(90) })
    "#]],
    );
    check(
        "delete-archived-after-days = \"never\"\n",
        &expect![[r#"
        Ok(SharedConfig { minimum_owners: 2, quiet_days: 30, delete_archived_after_days: Never })
    "#]],
    );
    check(
        "delete-archived-after-days = \"nevr\"\n",
        &expect![[r#"
            Err(TOML parse error at line 1, column 30
              |
            1 | delete-archived-after-days = "nevr"
              |                              ^^^^^^
            expected a number of days or "never"
            )
        "#]],
    );
    check(
        "delete-archived-after-days = -1\n",
        &expect![[r#"
            Err(TOML parse error at line 1, column 30
              |
            1 | delete-archived-after-days = -1
              |                              ^^
            expected a number of days or "never"
            )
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
            unknown field `minimum-owner`, expected one of `minimum-owners`, `quiet-days`, `delete-archived-after-days`
            )
        "#]],
    );
}
