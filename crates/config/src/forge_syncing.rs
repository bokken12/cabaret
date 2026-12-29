use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result};

use crate::Setting;

/// What syncing exchanges with origin's forge. Exporting implies importing, since what a change
/// says differs from its forge change only by what importing has told it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ForgeSyncing {
    /// The forge is left to whichever device does sync with it; the logs bring what it imported.
    #[default]
    Off,
    /// Read pull requests into the logs of their changes.
    Import,
    /// Also open and edit pull requests to match the changes you own, as whoever syncs is whom the
    /// forge says did so: this writes where people who have never heard of Cabaret will see.
    ImportExport,
    /// The same for everyone's changes, for one device that exports for them all.
    ImportExportAll,
}

impl FromStr for ForgeSyncing {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "off" => Self::Off,
            "import" => Self::Import,
            "import-export" => Self::ImportExport,
            "import-export-all" => Self::ImportExportAll,
            _ => Err(format!("{value:?} is not off, import, import-export or import-export-all"))?,
        })
    }
}

impl fmt::Display for ForgeSyncing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "off",
            Self::Import => "import",
            Self::ImportExport => "import-export",
            Self::ImportExportAll => "import-export-all",
        })
    }
}

impl Setting for ForgeSyncing {
    const KEY: &'static str = "cabaret.forge.sync";
}
