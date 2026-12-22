use std::{num::NonZeroUsize, str::FromStr};

use serde::Deserialize;

use crate::{
    error::{Error, Result},
    merge_driver::MergeDriver,
};

/// What a repository's config file settles for every device alike.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SharedConfig {
    /// How many owners a change is to have before it goes up for review by all, or lands.
    #[serde(default = "two")]
    pub minimum_owners: NonZeroUsize,
    #[serde(default)]
    pub merge_driver: MergeDriver,
}

fn two() -> NonZeroUsize { NonZeroUsize::MIN.saturating_add(1) }

/// As a repository with no config file has it.
impl Default for SharedConfig {
    fn default() -> Self { Self { minimum_owners: two(), merge_driver: MergeDriver::default() } }
}

/// Reads the text of a config file.
impl FromStr for SharedConfig {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> { Ok(toml::from_str(text)?) }
}
