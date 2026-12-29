use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result};

use crate::Setting;

/// Whose changes syncing exports, where [`ForgeSyncing`](crate::ForgeSyncing) has it export. Apart
/// from that, so that what would be exported can be looked over first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ForgeExporting {
    /// Those you own, as the forge attributes what is exported to whoever syncs.
    #[default]
    Yours,
    /// Everyone's, for one device that exports for them all.
    All,
}

impl FromStr for ForgeExporting {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "yours" => Self::Yours,
            "all" => Self::All,
            _ => Err(format!("{value:?} is not yours or all"))?,
        })
    }
}

impl fmt::Display for ForgeExporting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Yours => "yours",
            Self::All => "all",
        })
    }
}

impl Setting for ForgeExporting {
    const KEY: &'static str = "cabaret.forge.export";
}
