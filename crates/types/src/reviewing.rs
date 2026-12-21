use serde::{Deserialize, Serialize};
use strum::{Display, EnumString, VariantNames};

/// Who a change is up for review by. Owners review every file of their changes; once files carry
/// review obligations of their own, `All` will also ask those obligated.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Display, EnumString, VariantNames)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
#[cfg_attr(feature = "napi", napi_derive::napi(string_enum = "kebab-case"))]
pub enum Reviewing {
    /// Not yet up for review, as while being written.
    #[default]
    None,
    Owners,
    All,
}

impl Reviewing {
    /// The next wider audience, if any.
    pub fn widened(self) -> Option<Self> {
        match self {
            Self::None => Some(Self::Owners),
            Self::Owners => Some(Self::All),
            Self::All => None,
        }
    }
}
