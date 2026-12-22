use std::{num::NonZeroUsize, str::FromStr};

use serde::Deserialize;

use crate::error::{Error, Result};

/// What a repository's config file settles for every device alike.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SharedConfig {
    /// How many owners a change is to have before it goes up for review by all, or lands.
    #[serde(default = "two")]
    pub minimum_owners: NonZeroUsize,
    /// How many days a landed change can go without a land or a reviewer's mark before what they
    /// have left of it leaves their home.
    #[serde(default = "thirty")]
    pub quiet_days: u16,
}

fn thirty() -> u16 { 30 }

fn two() -> NonZeroUsize { NonZeroUsize::MIN.saturating_add(1) }

/// As a repository with no config file has it.
impl Default for SharedConfig {
    fn default() -> Self { Self { minimum_owners: two(), quiet_days: thirty() } }
}

/// Reads the text of a config file.
impl FromStr for SharedConfig {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> { Ok(toml::from_str(text)?) }
}
