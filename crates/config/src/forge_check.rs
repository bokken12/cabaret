use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result};

use crate::Setting;

/// Whether syncing posts the review check on origin's forge, stored as a git boolean. One device
/// posts for everyone, since the check is read from the logs all share.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ForgeCheck {
    #[default]
    Unposted,
    Posted,
}

impl FromStr for ForgeCheck {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        let posted: bool =
            gix::config::Boolean::try_from(value).map_err(|_| format!("{value:?} is not a boolean"))?.into();
        Ok(match posted {
            true => Self::Posted,
            false => Self::Unposted,
        })
    }
}

impl fmt::Display for ForgeCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Posted => "true",
            Self::Unposted => "false",
        })
    }
}

impl Setting for ForgeCheck {
    const KEY: &'static str = "cabaret.forge.check";
}
