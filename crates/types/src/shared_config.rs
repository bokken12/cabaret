use std::{num::NonZeroUsize, str::FromStr};

use serde::Deserialize;

use crate::error::{Error, Result};

// CR-someday(joel): adopt stable versioning like the log
/// What a repository's config file settles for every device alike.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct SharedConfig {
    /// How many owners a change is to have before it goes up for review by all, or lands,
    /// unless a parent's config asks for more.
    pub minimum_owners: NonZeroUsize,
    /// When an archived change's branch is deleted, its log going to origin's archive.
    pub delete_archived_after_days: DeleteAfterDays,
}

/// How many days nothing must have happened to something before it is deleted, if it ever is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", expecting = "expected a number of days or \"never\"")]
pub enum DeleteAfterDays {
    #[default]
    Never,
    #[serde(untagged)]
    Days(u16),
}

/// As a repository with no config file has it.
impl Default for SharedConfig {
    fn default() -> Self {
        Self { minimum_owners: NonZeroUsize::MIN, delete_archived_after_days: DeleteAfterDays::Never }
    }
}

/// Reads the text of a config file.
impl FromStr for SharedConfig {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> { Ok(toml::from_str(text)?) }
}
