use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

use crate::{
    error::{Error, Result},
    identity::Identity,
};

/// A letter, then letters, digits, `-` or `_`: never mistakable for an email or a count.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RoleName(String);

impl FromStr for RoleName {
    type Err = String;

    fn from_str(name: &str) -> std::result::Result<Self, String> {
        let rest = name.strip_prefix(|first: char| first.is_ascii_alphabetic());
        match rest.is_some_and(|rest| rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            true => Ok(Self(name.to_owned())),
            false => Err(format!("{name:?} cannot name a role")),
        }
    }
}

impl fmt::Display for RoleName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
}

/// A person, or everyone in a role, told apart by the `@` of an email or the `github:` of a forge account.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Member {
    Person(Identity),
    Role(RoleName),
}

impl FromStr for Member {
    type Err = String;

    fn from_str(member: &str) -> std::result::Result<Self, String> {
        if member.contains(char::is_whitespace) {
            return Err(format!("{member:?} is neither a person nor a role"));
        }
        match member.contains('@') || member.starts_with("github:") {
            true => member.parse().map(Self::Person).map_err(|error: Error| format!("{error:?}")),
            false => member.parse().map(Self::Role),
        }
    }
}

/// The members a role's file lists, one to a line, among blank lines and `#` comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role(pub BTreeSet<Member>);

impl FromStr for Role {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        let lines = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
        lines.map(str::parse).collect::<std::result::Result<_, _>>().map(Self)
    }
}

/// The people in each role, with the roles a role names followed through to their own people.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Roles(BTreeMap<RoleName, BTreeSet<Identity>>);

impl Roles {
    /// Refuses a role that names one not `declared`, or that includes itself.
    pub fn resolve(declared: &BTreeMap<RoleName, Role>) -> Result<Self> {
        let roles = declared.keys().map(|role| Ok((role.clone(), people(declared, role, &mut Vec::new())?)));
        roles.collect::<Result<_>>().map(Self)
    }

    pub fn members(&self, role: &RoleName) -> Result<&BTreeSet<Identity>> {
        Ok(self.0.get(role).ok_or_else(|| format!("no role is named {role}"))?)
    }

    /// The roles each person is in.
    pub fn held(&self) -> BTreeMap<&Identity, BTreeSet<&RoleName>> {
        let mut held: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for (role, people) in &self.0 {
            for person in people {
                held.entry(person).or_default().insert(role);
            }
        }
        held
    }
}

/// The people of `role`, reached `through` the roles that led to it.
fn people(
    declared: &BTreeMap<RoleName, Role>,
    role: &RoleName,
    through: &mut Vec<RoleName>,
) -> Result<BTreeSet<Identity>> {
    let Some(Role(members)) = declared.get(role) else {
        let naming = through.last().expect("only a role another names can be missing");
        Err(format!("{naming} names {role}, which is not a role"))?
    };
    if through.contains(role) {
        Err(format!("{role} includes itself"))?;
    }
    through.push(role.clone());
    let mut people = BTreeSet::new();
    for member in members {
        match member {
            Member::Person(person) => drop(people.insert(person.clone())),
            Member::Role(inner) => people.extend(self::people(declared, inner, through)?),
        }
    }
    through.pop();
    Ok(people)
}
