//! The sync loop: what it records, and that neither a failure nor waiting out an interval holds it up.

use std::{
    fs,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use cabaret_server::sync::{self, Schedule};
use expect_test::expect;

use super::fixture::{Fixture, alice, open_cabaret};

/// A bare origin holding `main`, and an empty repository on it.
fn cloned() -> (Fixture, Fixture) {
    let origin = Fixture::bare();
    origin.root("main", &[]);
    let clone = Fixture::with_origin(&origin);
    (origin, clone)
}

#[test]
fn records_when_it_synced() {
    let (origin, clone) = cloned();
    origin.create("child", "main", &alice());
    let (schedule, _woken) = Schedule::new();
    assert!(schedule.status().synced.is_none());
    schedule.sync(&clone.cabaret);
    let status = schedule.status();
    assert!(status.synced.is_some() && status.failing.is_none());
    assert!(clone.has_log("child"));
}

#[test]
fn failed_sync_is_recorded_and_the_next_retries() {
    let (origin, clone) = cloned();
    let (schedule, _woken) = Schedule::new();
    let (there, away) = (origin.path("project"), origin.path("away"));
    fs::rename(&there, &away).unwrap();
    schedule.sync(&clone.cabaret);
    let status = schedule.status();
    assert!(status.synced.is_none());
    expect![[r#"Could not verify that "<root>/project/./.bare" is a valid git directory before attempting to use it"#]]
        .assert_eq(&origin.redact(&status.failing.unwrap()));
    fs::rename(&away, &there).unwrap();
    schedule.sync(&clone.cabaret);
    let status = schedule.status();
    assert!(status.synced.is_some() && status.failing.is_none());
}

/// The interval is an hour, so only the first sync and one hastened happen within the test.
#[test]
fn loop_syncs_at_once_and_again_when_hastened() {
    let (origin, clone) = cloned();
    let (schedule, woken) = Schedule::new();
    let schedule = Arc::new(schedule);
    let cabaret = open_cabaret(clone.path("main"));
    thread::spawn({
        let schedule = Arc::clone(&schedule);
        move || sync::run(&cabaret, &schedule, &woken, Duration::from_secs(3600))
    });
    let synced_after = |earlier: Option<Instant>| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let synced = schedule.status().synced;
            if synced > earlier {
                return synced;
            }
            assert!(Instant::now() < deadline, "the loop did not sync");
            thread::sleep(Duration::from_millis(10));
        }
    };
    let first = synced_after(None);
    assert!(!clone.has_log("child"));
    origin.create("child", "main", &alice());
    schedule.hasten();
    synced_after(first);
    assert!(clone.has_log("child"));
}
