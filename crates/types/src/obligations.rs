use std::{collections::BTreeSet, num::NonZeroUsize, path::Path, str::FromStr};

use gix::pathspec::{self, Search, SearchMode};
use nonempty_collections::{NEBTreeSet, NEVec};
use serde::Deserialize;

use crate::{
    error::{Error, Result},
    identity::Identity,
    pathspec::Pathspec,
    repo_path::RepoPath,
    roles::{Member, RoleName, Roles},
};

/// Whose review a rule asks for: any one of its alternatives. Written as alternatives separated
/// by `|`, each of them parts joined by `&`. There are no parentheses: what must hold besides
/// is a further rule.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Demand(pub NEVec<Alternative>);

/// Parts that must all be met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alternative(pub NEVec<Part>);

/// A person, or `N of` a role, a bare role being one of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Person(Identity),
    Role { count: NonZeroUsize, role: RoleName },
}

impl Demand {
    /// Those whose review of a file would still count towards this, given who has `reviewed`
    /// it: `None` once it is met.
    pub fn asked(&self, roles: &Roles, reviewed: &BTreeSet<Identity>) -> Result<Option<NEBTreeSet<Identity>>> {
        let mut asked = BTreeSet::new();
        for alternative in &self.0 {
            match alternative.asked(roles, reviewed)? {
                Some(unmet) => asked.extend(unmet),
                None => return Ok(None),
            }
        }
        Ok(NEBTreeSet::try_from_set(asked))
    }
}

impl Alternative {
    fn asked(&self, roles: &Roles, reviewed: &BTreeSet<Identity>) -> Result<Option<NEBTreeSet<Identity>>> {
        let mut asked = BTreeSet::new();
        for part in &self.0 {
            asked.extend(part.asked(roles, reviewed)?.into_iter().flatten());
        }
        Ok(NEBTreeSet::try_from_set(asked))
    }
}

impl Part {
    fn asked(&self, roles: &Roles, reviewed: &BTreeSet<Identity>) -> Result<Option<NEBTreeSet<Identity>>> {
        Ok(match self {
            Self::Person(person) => (!reviewed.contains(person)).then(|| NEBTreeSet::new(person.clone())),
            Self::Role { count, role } => {
                let members = roles.members(role)?;
                if members.len() < count.get() {
                    Err(format!("{count} of {role} asks for more than its {} members", members.len()))?;
                }
                match members.intersection(reviewed).count() >= count.get() {
                    true => None,
                    false => NEBTreeSet::try_from_set(members.difference(reviewed).cloned().collect()),
                }
            }
        })
    }
}

impl FromStr for Demand {
    type Err = String;

    fn from_str(demand: &str) -> std::result::Result<Self, String> {
        let alternatives = demand.split('|').map(str::parse).collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Self(NEVec::try_from_vec(alternatives).expect("a split has a first piece")))
    }
}

impl TryFrom<String> for Demand {
    type Error = String;

    fn try_from(demand: String) -> std::result::Result<Self, String> { demand.parse() }
}

impl FromStr for Alternative {
    type Err = String;

    fn from_str(alternative: &str) -> std::result::Result<Self, String> {
        let parts = alternative.split('&').map(str::parse).collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Self(NEVec::try_from_vec(parts).expect("a split has a first piece")))
    }
}

impl FromStr for Part {
    type Err = String;

    fn from_str(part: &str) -> std::result::Result<Self, String> {
        match *part.split_whitespace().collect::<Vec<_>>() {
            [member] => Ok(match member.parse()? {
                Member::Person(person) => Self::Person(person),
                Member::Role(role) => Self::Role { count: NonZeroUsize::MIN, role },
            }),
            [count, "of", role] => Ok(Self::Role {
                count: count.parse().map_err(|_| format!("{count:?} is not a number of reviewers"))?,
                role: role.parse()?,
            }),
            _ => Err(format!("{part:?} is neither a person, a role, nor `N of` a role")),
        }
    }
}

// CR-someday(joel): adopt stable versioning like the log
/// What an obligations file says of its directory and all below it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Obligations {
    /// Whether the rules of the directories above apply here too.
    #[serde(default = "inherits")]
    pub inherit: bool,
    #[serde(default, rename = "rule")]
    pub rules: Vec<Rule>,
}

fn inherits() -> bool { true }

/// Reads the text of an obligations file.
impl FromStr for Obligations {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> { Ok(toml::from_str(text)?) }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "StoredRule")]
pub struct Rule {
    /// Matched from the directory of the obligations file, `*` staying within a directory and
    /// `**` crossing them.
    pub files: NEVec<Pathspec>,
    /// Must be met before the change lands.
    pub block: Option<Demand>,
    /// Asks for review without holding the land.
    pub follow: Option<Demand>,
}

impl Rule {
    /// This rule as one for each of its demands.
    pub fn split(self) -> impl Iterator<Item = Self> {
        let Self { files, block, follow } = self;
        let block = block.map(|block| Self { files: files.clone(), block: Some(block), follow: None });
        block.into_iter().chain(follow.map(|follow| Self { files, block: None, follow: Some(follow) }))
    }

    /// Whether this rule, in the obligations file of `directory` (the root when `None`),
    /// applies to the file at `path`.
    pub fn applies_to(&self, directory: Option<&RepoPath>, path: &RepoPath) -> Result<bool> {
        let patterns = self.files.iter().map(|pattern| pattern.0.clone());
        let directory = directory.map(|directory| Path::new(directory.as_ref()));
        let mut search = Search::from_specs(patterns, directory, Path::new(""))?;
        let matched = search.pattern_matching_relative_path(path.as_bstr(), Some(false), &mut |_, _, _, _| false);
        Ok(matched.is_some_and(|matched| !matched.is_excluded()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredRule {
    files: Vec<String>,
    block: Option<Demand>,
    follow: Option<Demand>,
}

impl TryFrom<StoredRule> for Rule {
    type Error = String;

    fn try_from(StoredRule { files, block, follow }: StoredRule) -> std::result::Result<Self, String> {
        if block.is_none() && follow.is_none() {
            Err(format!("the rule for {files:?} asks for no review"))?;
        }
        let defaults = pathspec::Defaults { search_mode: SearchMode::PathAwareGlob, ..Default::default() };
        let patterns = files.iter().map(|pattern| pathspec::parse(pattern.as_bytes(), defaults).map(Pathspec));
        let patterns = patterns.collect::<std::result::Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
        let files = NEVec::try_from_vec(patterns).ok_or("a rule names no files")?;
        Ok(Self { files, block, follow })
    }
}
