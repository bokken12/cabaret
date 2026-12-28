use std::{num::NonZeroUsize, str::FromStr};

use gix::glob::{Pattern, pattern::Case, wildmatch};
use nonempty_collections::NEVec;

use crate::{
    identity::Identity,
    obligations::{Alternative, Demand, Part},
    repo_path::RepoPath,
};

/// A `CODEOWNERS` file as GitHub reads it: the last rule matching a file alone says who owns it.
/// A line GitHub would skip is refused instead, since skipping it leaves files unowned.
#[derive(Debug, PartialEq, Eq)]
pub struct CodeOwners(Vec<OwnersRule>);

#[derive(Debug, PartialEq, Eq)]
struct OwnersRule {
    pattern: Pattern,
    /// Any one of the owners; `None` leaves the files unowned.
    owners: Option<Demand>,
}

impl CodeOwners {
    /// Whose review a change to the file at `path` needs: any one of its owners.
    pub fn of(&self, path: &RepoPath) -> Option<&Demand> {
        self.0.iter().rev().find(|rule| rule.matches(path))?.owners.as_ref()
    }

    /// What each rule that names owners asks.
    pub fn demands(&self) -> impl Iterator<Item = &Demand> { self.0.iter().filter_map(|rule| rule.owners.as_ref()) }
}

impl OwnersRule {
    /// Whether the pattern matches the file or a directory holding it. Unlike in a `.gitignore`,
    /// one ending in `/*` does not reach into the directories it matches.
    fn matches(&self, path: &RepoPath) -> bool {
        let path: &str = path.as_ref();
        let matches = |path: &str, is_dir| {
            let name = path.rfind('/').map(|slash| slash + 1);
            let mode = wildmatch::Mode::NO_MATCH_SLASH_LITERAL;
            self.pattern.matches_repo_relative_path(path.into(), name, Some(is_dir), Case::Sensitive, mode)
        };
        let direct = self.pattern.to_string().ends_with("/*");
        matches(path, false) || !direct && path.match_indices('/').any(|(end, _)| matches(&path[..end], true))
    }
}

impl FromStr for CodeOwners {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut rules = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim_start();
            if !line.is_empty() && !line.starts_with('#') {
                rules.push(line.parse().map_err(|error| format!("line {}: {error}", index + 1))?);
            }
        }
        Ok(Self(rules))
    }
}

impl FromStr for OwnersRule {
    type Err = String;

    fn from_str(line: &str) -> Result<Self, String> {
        let mut escaped = false;
        let end = line.find(|c: char| {
            let ends = c.is_whitespace() && !escaped;
            escaped = c == '\\' && !escaped;
            ends
        });
        let (pattern, owners) = line.split_at(end.unwrap_or(line.len()));
        if pattern.starts_with('!') || pattern.contains('[') {
            return Err(format!("{pattern:?} uses `!` or `[`, which CODEOWNERS does not support"));
        }
        let pattern = Pattern::from_bytes_without_negation(pattern.as_bytes())
            .ok_or_else(|| format!("{pattern:?} matches nothing"))?;
        let owners = owners.split_whitespace().take_while(|owner| !owner.starts_with('#'));
        let owners = owners.map(|owner| Ok(Alternative(NEVec::new(self::owner(owner)?))));
        Ok(Self { pattern, owners: NEVec::try_from_vec(owners.collect::<Result<_, String>>()?).map(Demand) })
    }
}

/// `@login`, `@organisation/team` or an email. A team is the role of its name, since only the
/// forge knows its members.
fn owner(owner: &str) -> Result<Part, String> {
    match owner.strip_prefix('@') {
        Some(account) => match account.split_once('/') {
            Some((_, team)) => Ok(Part::Role { count: NonZeroUsize::MIN, role: team.parse()? }),
            None if account.is_empty() => Err(format!("{owner:?} names no account")),
            None => Ok(Part::Person(Identity::github(account))),
        },
        None if owner.contains('@') => owner.parse(),
        None => Err(format!("{owner:?} is neither an account, a team nor an email")),
    }
}
