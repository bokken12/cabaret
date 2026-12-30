//! Doing the same to several changes, one after another: a form posted to [`PATH`], parsed into a
//! [`Sequence`], which writes back the fields it parses from.

use std::collections::BTreeSet;

use cabaret_lib::{Cabaret, ChangeId, Error, Result, safeguard::SafeguardKind};
use nonempty_collections::NEBTreeSet;
use strum::{Display, EnumString};

use crate::{
    action::{Action, Done},
    view::View,
};

/// Where sequences are posted.
pub const PATH: &str = "/act-each";

<<<<<<< opossum-scouring-qzs15fwm
/// What is done to each change, displayed as forms name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, EnumString)]
#[strum(serialize_all = "kebab-case")]
#[cfg_attr(feature = "napi", napi_derive::napi(string_enum = "kebab-case"))]
||||||| base
/// What is done to each change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
=======
/// What is done to each change, displayed as forms name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, EnumString)]
#[strum(serialize_all = "kebab-case")]
>>>>>>> banter-lethargic-qsnyrgfe
pub enum Each {
    Rebase,
    Land,
    ToggleArchived,
    ToggleEndorsed,
    WidenReviewing,
}

impl Each {
    /// What it comes to for `change` as it now is.
    pub fn action(self, cabaret: &Cabaret, change: &ChangeId) -> Result<Action> {
        let now = cabaret.snapshot(&**change)?;
        let change = change.clone();
        Ok(match self {
            Self::Rebase => Action::Rebase { change },
            Self::Land => Action::Land { change },
            Self::ToggleArchived if now.archived => Action::Unarchive { change },
            Self::ToggleArchived => Action::Archive { change },
            Self::ToggleEndorsed if now.endorsers.contains(&cabaret.identity()?) => Action::Unendorse { change },
            Self::ToggleEndorsed => Action::Endorse { change },
            Self::WidenReviewing => {
                let all = || format!("{} is already up for review by all", cabaret.called(&change).unwrap_or_default());
                let reviewing = now.reviewing.widened().ok_or_else(all)?;
                Action::SetReviewing { change, reviewing }
            }
<<<<<<< opossum-scouring-qzs15fwm
        };
        Ok(Action { change: change.clone(), kind })
    }

    /// Which of the changes `left` to go to: parents first. Archiving goes children first instead, once
    /// all there are to unarchive have been, as safeguards refuse to archive a change with open children.
    pub fn next(self, cabaret: &Cabaret, left: &NEBTreeSet<ChangeId>) -> Result<ChangeId> {
        if self == Each::Land {
            return cabaret.next_to_land(left);
        }
        let ordered = cabaret.parents_first(left.iter().cloned().collect())?;
        if self == Each::ToggleArchived {
            for change in &ordered {
                if cabaret.snapshot(&**change)?.archived {
                    return Ok(change.clone());
                }
            }
            return Ok(ordered.into_iter().next_back().expect("some are left"));
        }
        Ok(ordered.into_iter().next().expect("some are left"))
||||||| base
        };
        Ok(Action { change: change.clone(), kind })
=======
        })
>>>>>>> banter-lethargic-qsnyrgfe
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sequence {
    pub each: Each,
    pub changes: NEBTreeSet<ChangeId>,
    /// The safeguards that one of them may pass, those of the others being yet to be seen.
    pub allow: Option<(ChangeId, NEBTreeSet<SafeguardKind>)>,
    pub back: View,
}

/// How far a sequence got.
pub struct Ran {
    /// What was done, a line for each change.
    pub reports: Vec<String>,
    pub end: End,
}

pub enum End {
    Complete,
    /// The last report is of a change that is to be seen to before those `left`.
    Stopped {
        left: BTreeSet<ChangeId>,
    },
    /// Safeguards refused `action`, for the reasons in `why`; `again` goes on from there despite them.
    Refused {
        action: Action,
        why: Vec<String>,
        again: Box<Sequence>,
    },
    Failed(Error),
}

impl Sequence {
    /// Go through the changes, stopping at the first that cannot be completed.
    pub fn run(&self, cabaret: &Cabaret) -> Ran {
        let mut reports = Vec::new();
        let end = self.go(cabaret, &mut reports).unwrap_or_else(End::Failed);
        Ran { reports, end }
    }

    fn go(&self, cabaret: &Cabaret, reports: &mut Vec<String>) -> Result<End> {
        let mut left: BTreeSet<ChangeId> = self.changes.iter().cloned().collect();
        while let Some(changes) = NEBTreeSet::try_from_set(left.clone()) {
            let change = self.each.next(cabaret, &changes)?;
            let action = self.each.action(cabaret, &change)?;
            let allow = match &self.allow {
                Some((allowed, allow)) if *allowed == change => allow.iter().copied().collect(),
                _ => BTreeSet::new(),
            };
            match action.perform(cabaret, &allow) {
                Ok(Done { report, complete, .. }) => {
                    reports.push(report);
                    left.remove(&change);
                    if !complete {
                        return Ok(End::Stopped { left });
                    }
                }
                Err(Error::Refused(refused)) => {
                    let kinds = allow.into_iter().chain(refused.iter().map(SafeguardKind::from)).collect();
                    let allow = NEBTreeSet::try_from_set(kinds).expect("something refused it");
                    let again = Box::new(Self { changes, allow: Some((change, allow)), ..self.clone() });
                    return Ok(End::Refused { action, why: refused.iter().map(ToString::to_string).collect(), again });
                }
                Err(error) => return Err(error),
            }
        }
        Ok(End::Complete)
    }

    /// The form's fields, in the order [`Self::parse`] may read them back.
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        let Self { each, changes, allow, back } = self;
        let mut fields = vec![("each", each.to_string())];
        fields.extend(changes.iter().map(|change| ("change", change.to_string())));
        if let Some((change, kinds)) = allow {
            fields.push(("allowed", change.to_string()));
            fields.extend(kinds.iter().map(|kind| ("allow", kind.to_string())));
        }
        fields.push(("back", back.href()));
        fields
    }

    /// The sequence a posted form's `body` asks for; `None` for one no form here would post.
    pub fn parse(body: &str) -> Option<Self> {
        let (mut each, mut changes, mut allowed, mut kinds, mut back) =
            (None, BTreeSet::new(), None, BTreeSet::new(), None);
        for (name, value) in form_urlencoded::parse(body.as_bytes()) {
            let fresh = match &*name {
                "each" => each.replace(value.parse().ok()?).is_none(),
                "change" => changes.insert(value.parse().ok()?),
                "allowed" => allowed.replace(value.parse().ok()?).is_none(),
                "allow" => kinds.insert(value.parse().ok()?),
                "back" => back.replace(View::from_href(&value)?).is_none(),
                _ => false,
            };
            if !fresh {
                return None;
            }
        }
        let allow = match (allowed, NEBTreeSet::try_from_set(kinds)) {
            (Some(change), Some(kinds)) => Some((change, kinds)),
            (None, None) => None,
            _ => return None,
        };
        Some(Self { each: each?, changes: NEBTreeSet::try_from_set(changes)?, allow, back: back? })
    }
}
