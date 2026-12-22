use std::{fmt, str::FromStr};

use cabaret_types::{Error, Result};

use crate::Setting;

/// How editors show pages; diffs are the editor's own either way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageFormat {
    /// Laid out as the web UI's are, in the editor's colors.
    #[default]
    Html,
    /// Drawn in a text buffer, where the editor's own keys, search and selections work.
    Text,
}

impl FromStr for PageFormat {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "html" => Self::Html,
            "text" => Self::Text,
            _ => Err(format!("{value:?} is not html or text"))?,
        })
    }
}

impl fmt::Display for PageFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Html => "html",
            Self::Text => "text",
        })
    }
}

impl Setting for PageFormat {
    const KEY: &'static str = "cabaret.vscode.pages";
}
