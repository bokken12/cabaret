use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result};

use crate::Setting;

/// The most writes to the forge one sync may make. A sync that would make more makes none, since a
/// flood of them is more likely a mistake than what anyone wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForgeExportLimit(pub usize);

impl Default for ForgeExportLimit {
    fn default() -> Self { Self(10) }
}

impl FromStr for ForgeExportLimit {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(Self(value.parse().map_err(|_| format!("{value:?} is not a number of exports"))?))
    }
}

impl fmt::Display for ForgeExportLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
}

impl Setting for ForgeExportLimit {
    const KEY: &'static str = "cabaret.forge.exportLimit";
}
