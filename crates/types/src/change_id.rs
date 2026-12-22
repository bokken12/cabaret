use std::{array, borrow::Borrow, fmt, ops::Deref, str::FromStr, sync::LazyLock};

use gix::{
    bstr::BStr,
    refs::{FullName, PartialName, PartialNameRef},
};
use ref_cast::RefCast;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::Result;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChangeId(pub PartialName);

#[derive(PartialEq, Eq, PartialOrd, Ord, RefCast)]
#[repr(transparent)]
pub struct ChangeIdRef(PartialNameRef);

/// EFF's large word list for passphrases, less its hyphenated words: <https://www.eff.org/dice>,
/// under CC BY 3.0 US.
static WORDS: LazyLock<Vec<&str>> = LazyLock::new(|| include_str!("words.txt").lines().collect());

/// Crockford's base32 digits, which leave out letters that look like others.
const DIGITS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

impl ChangeId {
    /// A new id, like `walnut-ember-7k3qx9fm`: two words to know it by, then digits that bring it
    /// to 65 bits of entropy, so that ids made on devices yet to sync do not collide.
    pub fn generate() -> Self {
        let [first, second] = array::from_fn(|_| {
            let mut bits = [0; size_of::<usize>()];
            getrandom::fill(&mut bits).expect("the system gives random bytes");
            // The bias of the remainder is negligible, there being so few words.
            WORDS[usize::from_ne_bytes(bits) % WORDS.len()]
        });
        let mut tail = [0; 8];
        getrandom::fill(&mut tail).expect("the system gives random bytes");
        let tail: String = tail.iter().map(|byte| char::from(DIGITS[usize::from(byte % 32)])).collect();
        format!("{first}-{second}-{tail}").parse().expect("words and digits make a ref name")
    }

    /// The change whose [`ChangeIdRef::log_name`] is `name`.
    pub fn from_log_name(name: &str) -> Result<Self> {
        let id: Self = name.replace("%2F", "/").replace("%25", "%").parse()?;
        if id.log_name() != name {
            Err(format!("no change has its log at {name}"))?;
        }
        Ok(id)
    }
}

impl Borrow<ChangeIdRef> for ChangeId {
    fn borrow(&self) -> &ChangeIdRef { ChangeIdRef::ref_cast(self.0.as_ref()) }
}

impl AsRef<ChangeIdRef> for ChangeId {
    fn as_ref(&self) -> &ChangeIdRef { self.borrow() }
}

impl Deref for ChangeId {
    type Target = ChangeIdRef;

    fn deref(&self) -> &Self::Target { self.borrow() }
}

impl ToOwned for ChangeIdRef {
    type Owned = ChangeId;

    fn to_owned(&self) -> Self::Owned { ChangeId(self.0.to_owned()) }
}

impl ChangeIdRef {
    pub const LOG_REF_PREFIX: &'static str = "refs/cabaret/changes/";
    /// Where fetching keeps origin's logs, outside `refs/remotes/origin/` so no branch name can collide.
    pub const ORIGIN_LOG_REF_PREFIX: &'static str = "refs/cabaret/remotes/origin/changes/";

    pub fn branch_ref(&self) -> FullName {
        FullName::try_from(format!("refs/heads/{self}")).expect("a partial name is valid under refs/heads/")
    }

    pub fn origin_branch_ref(&self) -> FullName {
        FullName::try_from(format!("refs/remotes/origin/{self}"))
            .expect("a partial name is valid under refs/remotes/origin/")
    }

    /// What the change's log is kept as: its id with each `/` escaped. A log outlives its branch, so
    /// that of `a` would otherwise be in the way of that of `a/b`.
    pub fn log_name(&self) -> String { self.to_string().replace('%', "%25").replace('/', "%2F") }

    pub fn log_ref(&self) -> FullName {
        FullName::try_from(format!("{}{}", Self::LOG_REF_PREFIX, self.log_name()))
            .expect("a partial name is valid under refs/cabaret/changes/")
    }

    pub fn origin_log_ref(&self) -> FullName {
        FullName::try_from(format!("{}{}", Self::ORIGIN_LOG_REF_PREFIX, self.log_name()))
            .expect("a partial name is valid under refs/cabaret/remotes/origin/changes/")
    }

    pub fn as_bstr(&self) -> &BStr { self.0.as_bstr() }
}

impl fmt::Display for ChangeIdRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
}

impl fmt::Display for ChangeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { fmt::Display::fmt(self.as_ref(), f) }
}

impl fmt::Debug for ChangeIdRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { fmt::Debug::fmt(&self.to_string(), f) }
}

impl fmt::Debug for ChangeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { fmt::Debug::fmt(self.as_ref(), f) }
}

impl FromStr for ChangeId {
    type Err = gix::refs::name::Error;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> { PartialName::try_from(s).map(Self) }
}

impl Serialize for ChangeIdRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Serialize for ChangeId {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.as_ref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ChangeId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}
