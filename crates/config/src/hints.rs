use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result};

use crate::setting::{Setting, parse_boolean};

/// Whether frontends show keybinding hints, stored as a git boolean.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Hints {
    #[default]
    Shown,
    Hidden,
}

impl FromStr for Hints {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match parse_boolean(value)? {
            true => Self::Shown,
            false => Self::Hidden,
        })
    }
}

impl fmt::Display for Hints {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{}", *self == Self::Shown) }
}

impl Setting for Hints {
    const KEY: &'static str = "cabaret.vscode.hints";
}
