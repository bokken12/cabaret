//! How a repository's config file is read.

use cabaret_types::SharedConfig;
use expect_test::{Expect, expect};

fn check(text: &str, expected: &Expect) { expected.assert_eq(&format!("{:?}\n", text.parse::<SharedConfig>())); }

#[test]
fn empty_file_holds_defaults() {
    check(
        "",
        &expect![[r#"
            Ok(SharedConfig { minimum_owners: 2, merge_driver: Text })
        "#]],
    );
    assert_eq!("".parse::<SharedConfig>().unwrap(), SharedConfig::default());
}

#[test]
fn minimum_owners_is_read() {
    check(
        "minimum-owners = 1\n",
        &expect![[r#"
            Ok(SharedConfig { minimum_owners: 1, merge_driver: Text })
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
            unknown field `minimum-owner`, expected `minimum-owners` or `merge-driver`
            )
        "#]],
    );
}

#[test]
fn merge_driver_is_read() {
    check(
        "merge-driver = \"text\"\n",
        &expect![[r#"
        Ok(SharedConfig { minimum_owners: 2, merge_driver: Text })
    "#]],
    );
    check(
        "merge-driver = { mergiraf = \"0.20.0\" }\n",
        &expect![[r#"
        Ok(SharedConfig { minimum_owners: 2, merge_driver: Mergiraf(Version([0, 20, 0])) })
    "#]],
    );
}

#[test]
fn mergiraf_without_an_exact_version_is_refused() {
    check(
        "merge-driver = \"mergiraf\"\n",
        &expect![[r#"
        Err(TOML parse error at line 1, column 16
          |
        1 | merge-driver = "mergiraf"
          |                ^^^^^^^^^^
        invalid type: unit variant, expected newtype variant
        )
    "#]],
    );
    check(
        "merge-driver = { mergiraf = \"0.20\" }\n",
        &expect![[r#"
        Err(TOML parse error at line 1, column 16
          |
        1 | merge-driver = { mergiraf = "0.20" }
          |                ^^^^^^^^^^^^^^^^^^^^^
        "0.20" is not a version, such as 1.2.3
        )
    "#]],
    );
}

#[test]
fn merge_command_is_refused() {
    check(
        "merge-driver = \"rm -rf .\"\n",
        &expect![[r#"
    Err(TOML parse error at line 1, column 16
      |
    1 | merge-driver = "rm -rf ."
      |                ^^^^^^^^^^
    unknown variant `rm -rf .`, expected `text` or `mergiraf`
    )
"#]],
    );
}
