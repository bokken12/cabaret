use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::Error;

/// Someone who acts or is asked to: an email, as git's `user.email` has it, or a forge account
/// such as `github:alice`. Either is accepted wherever a person is named.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "napi", napi_derive::napi(transparent))]
pub struct Identity(pub String);

impl From<String> for Identity {
    fn from(s: String) -> Self { Self(s) }
}

impl AsRef<str> for Identity {
    fn as_ref(&self) -> &str { &self.0 }
}

impl fmt::Display for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}

impl FromStr for Identity {
    type Err = Error;

    fn from_str(identity: &str) -> Result<Self, Error> {
        if identity.is_empty() || identity.contains(['<', '>', '\n']) {
            Err(format!("{identity:?} cannot be a git user.email"))?;
        }
        Ok(Self(identity.to_owned()))
    }
}
