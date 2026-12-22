use std::{fmt, str::FromStr};

use serde::Deserialize;

/// What merges the files both sides of a merge changed. A known tool rather than any command, since
/// the config naming it is in the tree, and so written by whoever wrote the change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MergeDriver {
    /// Line by line.
    #[default]
    Text,
    /// By syntax, with exactly this version of mergiraf, as another may merge differently.
    Mergiraf(Version),
}

/// A release, as `major.minor.patch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Version([u32; 3]);

impl FromStr for Version {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let numbers: Option<Vec<u32>> = text.split('.').map(|number| number.parse().ok()).collect();
        let version = numbers.and_then(|numbers| numbers.try_into().ok()).map(Self);
        version.ok_or_else(|| format!("{text:?} is not a version, such as 1.2.3"))
    }
}

impl TryFrom<String> for Version {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> { text.parse() }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}
