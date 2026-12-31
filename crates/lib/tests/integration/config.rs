//! Settings live in git config: writing one rewrites the scope's file, and the writer reads the
//! new value back without reopening.

use cabaret_lib::{Hints, Identity, Prefix, Scope, SyncInterval};
use expect_test::{Expect, expect};
use jiff::{Timestamp, tz::TimeZone};

use super::fixture::{Fixture, bob, id};

#[test]
fn set_setting_is_written_to_local_config_and_read_back() {
    let mut fixture = Fixture::new();
    fixture.cabaret.set_config(Scope::Local, &bob()).unwrap();
    assert_eq!(fixture.cabaret.config::<Identity>().unwrap(), Some(bob()));
    assert_eq!(fixture.cabaret.identity().unwrap(), bob());
    expect![[r#"
        [user]
        	name = Alice Test
        	email = bob@example.com
    "#]]
    .assert_eq(&fixture.local_config("user"));
}

#[test]
fn unset_setting_is_removed_from_local_config() {
    let mut fixture = Fixture::new();
    fixture.cabaret.unset_config::<Identity>(Scope::Local).unwrap();
    expect![[r#"
        [user]
        	name = Alice Test
    "#]]
    .assert_eq(&fixture.local_config("user"));
}

#[test]
fn unsetting_absent_setting_is_refused() {
    let mut fixture = Fixture::new();
    fixture.cabaret.unset_config::<Identity>(Scope::Local).unwrap();
    let error = fixture.cabaret.unset_config::<Identity>(Scope::Local).unwrap_err();
    expect!["user.email is not set in local config"].assert_eq(&format!("{error:?}"));
}

#[test]
fn malformed_identity_is_refused() {
    let error = "Bob <bob@example.com>".parse::<Identity>().unwrap_err();
    expect![[r#""Bob <bob@example.com>" cannot be a git user.email"#]].assert_eq(&format!("{error:?}"));
}

#[test]
fn hints_parse_as_git_booleans() {
    let parsed =
        ["true", "yes", "on", "1", "false", "no", "off", "0", "maybe"].map(|value| (value, value.parse::<Hints>()));
    expect![[r#"
        [
            (
                "true",
                Ok(
                    Shown,
                ),
            ),
            (
                "yes",
                Ok(
                    Shown,
                ),
            ),
            (
                "on",
                Ok(
                    Shown,
                ),
            ),
            (
                "1",
                Ok(
                    Shown,
                ),
            ),
            (
                "false",
                Ok(
                    Hidden,
                ),
            ),
            (
                "no",
                Ok(
                    Hidden,
                ),
            ),
            (
                "off",
                Ok(
                    Hidden,
                ),
            ),
            (
                "0",
                Ok(
                    Hidden,
                ),
            ),
            (
                "maybe",
                Err(
                    "maybe" is not a boolean,
                ),
            ),
        ]
    "#]]
    .assert_debug_eq(&parsed);
}

#[test]
fn sync_interval_parses_as_seconds_with_zero_never() {
    let parsed = ["60", "0", "-1", "1m"].map(|value| (value, value.parse::<SyncInterval>()));
    expect![[r#"
        [
            (
                "60",
                Ok(
                    Seconds(
                        60,
                    ),
                ),
            ),
            (
                "0",
                Ok(
                    Never,
                ),
            ),
            (
                "-1",
                Err(
                    "-1" is not a number of seconds,
                ),
            ),
            (
                "1m",
                Err(
                    "1m" is not a number of seconds,
                ),
            ),
        ]
    "#]]
    .assert_debug_eq(&parsed);
}

/// `template` applied to `walnut-ember` on 2026-09-24 at 15:04:05 UTC, or why it cannot be.
fn check_prefix(template: &str, expected: &Expect) {
    let now = "2026-09-24T15:04:05Z".parse::<Timestamp>().unwrap().to_zoned_datetime(TimeZone::UTC);
    let applied = template.parse::<Prefix>().and_then(|prefix| prefix.apply(&id("walnut-ember"), &now));
    expected.assert_eq(&match applied {
        Ok(id) => id.to_string(),
        Err(error) => format!("{error:?}"),
    });
}

#[test]
fn prefix_goes_before_id() {
    check_prefix("", &expect!["walnut-ember"]);
    check_prefix("joel-", &expect!["joel-walnut-ember"]);
    check_prefix("joel/", &expect!["joel/walnut-ember"]);
}

#[test]
fn prefix_escapes_expand_to_creation_time() { check_prefix("joel/%Y%m%d-", &expect!["joel/20260924-walnut-ember"]); }

#[test]
fn prefix_that_cannot_begin_an_id_is_refused() {
    check_prefix(
        "%H:%M-",
        &expect![[r#""%H:%M-" cannot prefix a change id: Reference name contains invalid byte: ":""#]],
    );
    check_prefix(
        "%J-",
        &expect![[
            r#""%J-" cannot prefix a change id: strftime formatting failed: found unrecognized specifier directive `J`"#
        ]],
    );
}

#[test]
fn generated_ids_take_the_configured_prefix() {
    let mut fixture = Fixture::new();
    assert!(!fixture.cabaret.generate_id().unwrap().to_string().contains('/'));
    fixture.cabaret.set_config(Scope::Local, &"alice/".parse::<Prefix>().unwrap()).unwrap();
    assert!(fixture.cabaret.generate_id().unwrap().to_string().starts_with("alice/"));
}
