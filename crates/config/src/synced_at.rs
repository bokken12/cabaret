use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result, TimestampS};

use crate::Setting;

/// When this repository's last successful sync with origin began fetching: what it holds of
/// origin is at least as fresh as this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncedAt(pub TimestampS);

impl FromStr for SyncedAt {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(Self(value.parse().map_err(|_| format!("{value:?} is not a time in seconds"))?))
    }
}

impl fmt::Display for SyncedAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{}", self.0) }
}

impl Setting for SyncedAt {
    const KEY: &'static str = "cabaret.synced";
}
