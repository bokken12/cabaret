use std::{fmt, str::FromStr};

use cabaret_types::{ChangeId, ChangeIdRef, Error, Result};
use jiff::{Timestamp, ZonedDateTime, fmt::strtime, tz::TimeZone};

use crate::Setting;

/// Put before the generated id of each change you create, such as to have your name on its branch.
/// Its strftime escapes (`%Y`, `%m`, `%d`, …) expand to the time the change is created.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Prefix(String);

impl Prefix {
    /// `id` behind this prefix, for a change created at `now`.
    pub fn apply(&self, id: &ChangeIdRef, now: &ZonedDateTime) -> Result<ChangeId> {
        Ok(format!("{}{id}", strtime::format(&self.0, now)?).parse()?)
    }
}

impl FromStr for Prefix {
    type Err = Error;

    fn from_str(template: &str) -> Result<Self> {
        let prefix = Self(template.to_owned());
        prefix
            .apply(&ChangeId::generate(), &Timestamp::UNIX_EPOCH.to_zoned_datetime(TimeZone::UTC))
            .map_err(|error| format!("{template:?} cannot prefix a change id: {error:?}"))?;
        Ok(prefix)
    }
}

impl fmt::Display for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}

impl Setting for Prefix {
    const KEY: &'static str = "cabaret.prefix";
}
