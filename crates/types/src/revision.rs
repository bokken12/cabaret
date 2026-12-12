use std::{fmt, str::FromStr};

use gix::ObjectId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

// TODO-someday(joel): extract serialize-as-hash as its own type?
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RevisionId(pub ObjectId);

impl fmt::Display for RevisionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { fmt::Display::fmt(&self.0, f) }
}

impl From<RevisionId> for ObjectId {
    fn from(revision: RevisionId) -> Self { revision.0 }
}

impl FromStr for RevisionId {
    type Err = <ObjectId as FromStr>::Err;

    fn from_str(hex: &str) -> std::result::Result<Self, Self::Err> { hex.parse().map(Self) }
}

impl Serialize for RevisionId {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for RevisionId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}
