use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result};

use crate::setting::{Setting, parse_boolean};

/// Whether syncing writes to the forge what changes say that their forge changes do not, stored
/// as a git boolean. Importing from the forge needs no such leave: it only reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ForgeExporting {
    #[default]
    Off,
    On,
}

impl FromStr for ForgeExporting {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match parse_boolean(value)? {
            true => Self::On,
            false => Self::Off,
        })
    }
}

impl fmt::Display for ForgeExporting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{}", *self == Self::On) }
}

impl Setting for ForgeExporting {
    const KEY: &'static str = "cabaret.forge.export";
}
