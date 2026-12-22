use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize};

use crate::Error;

/// The id a forge gives one event in a forge change's history, such as a rename or a review.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct ForgeEventId(String);

impl fmt::Display for ForgeEventId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}

impl FromStr for ForgeEventId {
    type Err = Error;

    fn from_str(id: &str) -> Result<Self, Error> {
        if id.is_empty() || id.contains(char::is_whitespace) {
            Err(format!("{id:?} cannot be a forge event id"))?;
        }
        Ok(Self(id.to_owned()))
    }
}

impl<'de> Deserialize<'de> for ForgeEventId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        id.parse().map_err(|error| serde::de::Error::custom(format!("{error:?}")))
    }
}
