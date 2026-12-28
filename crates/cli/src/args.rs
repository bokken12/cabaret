//! Argument values: safeguard kinds, and those needing the repository: parsing revisions,
//! and completing changes and revisions.

use std::{ffi::OsStr, str::FromStr};

use cabaret_lib::{Cabaret, ChangeId, Result, Reviewing, RevisionId, safeguard::SafeguardKind};
use clap::builder::{PossibleValuesParser, StyledStr, TypedValueParser};
use clap_complete::{ArgValueCompleter, CompletionCandidate};
use strum::VariantNames;

pub fn safeguard_kind() -> impl TypedValueParser<Value = SafeguardKind> {
    PossibleValuesParser::new(SafeguardKind::VARIANTS)
        .map(|name| name.parse().expect("only safeguard kinds are possible"))
}

pub fn reviewing() -> impl TypedValueParser<Value = Reviewing> {
    PossibleValuesParser::new(Reviewing::VARIANTS).map(|name| name.parse().expect("only reviewing states are possible"))
}

/// `after..through`: every change after `after` up to `through`.
#[derive(Debug, Clone)]
pub struct Range {
    pub after: ChangeId,
    pub through: ChangeId,
}

impl FromStr for Range {
    type Err = String;

    /// No change's id holds `..`, as no git ref's name may.
    fn from_str(spec: &str) -> std::result::Result<Self, String> {
        let (after, through) = spec.split_once("..").ok_or("a range is two changes with '..' between")?;
        Ok(Self { after: parse_change(after)?, through: parse_change(through)? })
    }
}

/// What to rebase onto, and so which changes to rebase.
#[derive(Debug, Clone)]
pub enum Onto {
    /// One change, onto this parent of it.
    Parent(ChangeId),
    Range(Range),
}

impl FromStr for Onto {
    type Err = String;

    fn from_str(spec: &str) -> std::result::Result<Self, String> {
        match spec.contains("..") {
            true => spec.parse().map(Self::Range),
            false => parse_change(spec).map(Self::Parent),
        }
    }
}

fn parse_change(id: &str) -> std::result::Result<ChangeId, String> {
    id.parse().map_err(|error| format!("'{id}' is not a change: {error}"))
}

fn cabaret() -> Result<Cabaret> { Cabaret::open(std::env::current_dir()?) }

/// Every change, described by its title.
fn changes() -> Result<Vec<CompletionCandidate>> {
    let cabaret = cabaret()?;
    let mut titles = cabaret.titles()?;
    let candidate = |change: ChangeId| {
        CompletionCandidate::new(change.to_string()).help(titles.remove(&change).map(StyledStr::from))
    };
    Ok(cabaret.changes()?.into_iter().map(candidate).collect())
}

fn completer(candidates: fn() -> Result<Vec<CompletionCandidate>>) -> ArgValueCompleter {
    ArgValueCompleter::new(move |current: &OsStr| {
        let Some(current) = current.to_str() else { return Vec::new() };
        let mut candidates = candidates().unwrap_or_default();
        candidates.retain(|candidate| candidate.get_value().to_str().is_some_and(|value| value.starts_with(current)));
        candidates
    })
}

pub fn change_completer() -> ArgValueCompleter { completer(changes) }

/// Any revision spec is accepted; changes and HEAD are the ones worth offering.
pub fn revision_completer() -> ArgValueCompleter {
    completer(|| Ok(changes()?.into_iter().chain([CompletionCandidate::new("HEAD")]).collect()))
}

/// A clap value parser resolving `spec` in the repository at the working directory.
pub fn parse_revision(spec: &str) -> std::result::Result<RevisionId, String> {
    cabaret().and_then(|cabaret| cabaret.resolve(spec)).map_err(|error| format!("{error:?}"))
}
