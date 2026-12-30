//! Safeguards: checks that refuse an action unless the caller allows it anyway.

use std::{collections::BTreeSet, fmt};

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Serialize, Serializer};
use strum::{Display, EnumDiscriminants, EnumString, VariantNames};
use ts_rs::TS;

use crate::{
    change_id::ChangeId, identity::Identity, named_change::NamedChange, repo_path::RepoPath, workspace_id::WorkspaceId,
};

/// The most characters a title may have without [`Safeguard::LongTitle`] refusing it.
pub const MAX_TITLE: usize = 60;

/// The fewest characters an id may have without [`Safeguard::ShortId`] refusing it. Low, to catch
/// only what is surely too short; generated ids are well clear of it.
pub const MIN_CHOSEN_ID: usize = 10;

/// Any action's safeguard.
#[derive(Debug, Clone, PartialEq, Eq, EnumDiscriminants, Serialize, TS)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[strum_discriminants(
    name(SafeguardKind),
    doc = "A safeguard without its particulars, as frontends name one to allow it.",
    derive(PartialOrd, Ord, Display, EnumString, VariantNames, Serialize, Deserialize, TS),
    strum(serialize_all = "kebab-case"),
    serde(rename_all = "kebab-case"),
    cfg_attr(feature = "napi", napi_derive::napi(string_enum = "kebab-case"))
)]
pub enum Safeguard {
    /// Removing parents moves the change's base back (their work would be included in diff)
    BaseMoves {
        #[ts(as = "Vec<NamedChange>")]
        removed: NEBTreeSet<NamedChange>,
    },
    /// Obligations or role files at its tip cannot be read, so who must review is unknown.
    BrokenObligations {
        #[ts(as = "Vec<RepoPath>")]
        files: NEBTreeSet<RepoPath>,
    },
    /// Files would be left holding conflict markers.
    Conflicted {
        #[ts(as = "Vec<RepoPath>")]
        files: NEBTreeSet<RepoPath>,
    },
    /// The change has fewer owners than it is to have before it goes up for review by all, or lands.
    FewOwners { owners: usize, minimum: usize },
    /// Parents that will land and be archived, leaving a permanent change nowhere lasting to land.
    ImpermanentParents {
        #[ts(as = "Vec<NamedChange>")]
        parents: NEBTreeSet<NamedChange>,
    },
    /// The title is too long to read at a glance in the lists and messages that name the change.
    LongTitle { length: usize },
    // TODO-someday(joel): perhaps this should be made impossible by inserting a trivial ancestor?
    /// The change's parents share no ancestor, so they could never coalesce into one to land into.
    NoCommonAncestor {
        #[ts(as = "Vec<NamedChange>")]
        parents: NEBTreeSet<NamedChange>,
    },
    /// You do not own the change.
    NonOwner { you: Identity, owners: BTreeSet<Identity> },
    /// A parent should not be archived while its children are still open
    OpenChildren {
        #[ts(as = "Vec<NamedChange>")]
        children: NEBTreeSet<NamedChange>,
    },
    /// The change would be left with no owners to shepherd it.
    Ownerless,
    /// A parent to be merged in holds conflict markers, which would come along.
    ParentConflicted {
        parent: NamedChange,
        #[ts(as = "Vec<RepoPath>")]
        files: NEBTreeSet<RepoPath>,
    },
    /// The change would be left with no parent to land into.
    Parentless,
    /// Parent has outstanding review obligations, such that landing would duplicate review
    ParentUnreviewed {
        parent: NamedChange,
        #[ts(as = "Vec<Identity>")]
        reviewers: NEBTreeSet<Identity>,
    },
    /// The change was marked permanent, meant never to be archived.
    Permanent,
    /// Owners other than you would be removed, and may lose track of the change.
    RemovesOthers {
        #[ts(as = "Vec<Identity>")]
        owners: NEBTreeSet<Identity>,
    },
    /// The id chosen for a new change is so short that another device may well choose it too, and
    /// changes with one id have their logs merged.
    ShortId { id: ChangeId },
    /// The parent's obligations or role files have changed since the change last took it in, so whom
    /// landing should wait for is unknown until it is rebased.
    StaleObligations {
        parent: NamedChange,
        #[ts(as = "Vec<RepoPath>")]
        files: NEBTreeSet<RepoPath>,
    },
    /// A workspace has changes not yet committed, which deleting it would forget.
    Uncommitted {
        #[serde(serialize_with = "displayed")]
        #[ts(type = "string")]
        workspace: WorkspaceId,
    },
    /// Owners have not endorsed the change, so it is not ready to land.
    Unendorsed {
        #[ts(as = "Vec<Identity>")]
        owners: NEBTreeSet<Identity>,
    },
    /// The change adds `CR`s, not put off for later, that are still to be fixed.
    UnfixedCrs {
        #[ts(as = "Vec<RepoPath>")]
        files: NEBTreeSet<RepoPath>,
    },
    /// Fixing the parents would change them: some are archived, or already an ancestor of another.
    UnfixedParents { fixed: BTreeSet<NamedChange> },
    /// Submodules of a workspace hold commits on no remote, which deleting it would lose.
    UnpushedSubmodules {
        #[ts(as = "Vec<RepoPath>")]
        submodules: NEBTreeSet<RepoPath>,
    },
    /// Review obligations have not been satisfied, so it is not ready to land.
    Unreviewed {
        #[ts(as = "Vec<Identity>")]
        reviewers: NEBTreeSet<Identity>,
    },
}

fn displayed<S: Serializer>(value: &impl fmt::Display, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

/// `a, b, c`.
fn joined(items: impl IntoIterator<Item: fmt::Display>) -> String {
    items.into_iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", ")
}

impl fmt::Display for Safeguard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BaseMoves { removed } => write!(f, "its diff would take in the work of {}", joined(removed)),
            Self::BrokenObligations { files } => write!(f, "broken obligations in {}", joined(files)),
            Self::Conflicted { files } => write!(f, "conflicts in {}", joined(files)),
            Self::FewOwners { owners, minimum } => {
                write!(f, "it has fewer owners ({owners}) than the {minimum} it is to have")
            }
            Self::ImpermanentParents { parents } => write!(f, "parents not permanent: {}", joined(parents)),
            Self::LongTitle { length } => {
                write!(f, "its title is {length} characters, over {MAX_TITLE}; detail belongs in the description")
            }
            Self::NoCommonAncestor { parents } => {
                write!(f, "{} share no ancestor, so it could never land", joined(parents))
            }
            Self::NonOwner { you, owners } => match owners.is_empty() {
                true => write!(f, "you ({you}) are not an owner (it has no owners)"),
                false => write!(f, "you ({you}) are not an owner (owners: {})", joined(owners)),
            },
            Self::OpenChildren { children } => write!(f, "children still landing into it: {}", joined(children)),
            Self::Ownerless => f.write_str("it would have no owners"),
            Self::ParentConflicted { parent, files } => write!(f, "{parent} has conflicts in {}", joined(files)),
            Self::Parentless => f.write_str("it would have nowhere to land"),
            Self::ParentUnreviewed { parent, reviewers } => {
                write!(f, "files of {parent} left to review by: {}", joined(reviewers))
            }
            Self::Permanent => f.write_str("it is permanent"),
            Self::RemovesOthers { owners } => write!(f, "{} would no longer own it", joined(owners)),
            Self::ShortId { id } => {
                write!(f, "{id} is under {MIN_CHOSEN_ID} characters, so may be chosen twice; leave it to be generated")
            }
            Self::StaleObligations { parent, files } => {
                write!(f, "{parent} has since changed obligations in {}; rebase first", joined(files))
            }
            Self::Uncommitted { workspace } => write!(f, "workspace {workspace} has uncommitted changes"),
            Self::Unendorsed { owners } => write!(f, "owners not yet endorsed: {}", joined(owners)),
            Self::UnfixedCrs { files } => write!(f, "CRs left to fix in {}", joined(files)),
            Self::UnfixedParents { fixed } => match fixed.is_empty() {
                true => f.write_str("its parents need fixing, to none"),
                false => write!(f, "its parents need fixing, to {}", joined(fixed)),
            },
            Self::UnpushedSubmodules { submodules } => write!(f, "unpushed commits in {}", joined(submodules)),
            Self::Unreviewed { reviewers } => write!(f, "files left to review by: {}", joined(reviewers)),
        }
    }
}
