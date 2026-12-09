use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::Error;

// TODO-someday(joel): rename to "user" or "email"?
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "napi", napi_derive::napi(transparent))]
pub struct Identity(pub String);

impl Identity {
    /// Whether this is an account on a forge, written under the forge's name as `github:alice`,
    /// rather than an email.
    pub fn is_forge_account(&self) -> bool { self.0.starts_with("github:") }
}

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

    fn from_str(email: &str) -> Result<Self, Error> {
        if email.is_empty() || email.contains(['<', '>', '\n']) {
            Err(format!("{email:?} cannot be a git user.email"))?;
        }
        Ok(Self(email.to_owned()))
    }
}
