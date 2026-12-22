//! Safeguards: checks that refuse an action unless the caller allows it anyway.

use std::{collections::BTreeSet, fmt};

use nonempty_collections::NEBTreeSet;
use strum::{Display, EnumDiscriminants, EnumString, VariantNames};

use crate::{
    change_id::{ChangeId, ChangeIdRef},
    identity::Identity,
    repo_path::RepoPath,
    workspace_id::WorkspaceId,
};

/// The most characters a title may have without [`Safeguard::LongTitle`] refusing it.
pub const MAX_TITLE: usize = 60;

/// The fewest characters an id may have without [`Safeguard::ShortId`] refusing it. Low, to catch
/// only what is surely too short; generated ids are well clear of it.
pub const MIN_CHOSEN_ID: usize = 10;

/// Any action's safeguard.
#[derive(Debug, Clone, PartialEq, Eq, EnumDiscriminants)]
#[strum_discriminants(
    name(SafeguardKind),
    doc = "A safeguard without its particulars, as frontends name one to allow it.",
    derive(PartialOrd, Ord, Display, EnumString, VariantNames),
    strum(serialize_all = "kebab-case"),
    cfg_attr(feature = "napi", napi_derive::napi(string_enum = "kebab-case"))
)]
pub enum Safeguard {
    /// Removing parents moves the change's base back (their work would be included in diff)
    BaseMoves { removed: NEBTreeSet<ChangeId> },
    /// Obligations or role files at its tip cannot be read, so who must review is unknown.
    BrokenObligations { files: NEBTreeSet<RepoPath> },
    /// Files would be left holding conflict markers.
    Conflicted { files: NEBTreeSet<RepoPath> },
    /// The change has fewer owners than it is to have before it goes up for review by all, or lands.
    FewOwners { owners: usize, minimum: usize },
    /// Parents that will land and be archived, leaving a permanent change nowhere lasting to land.
    ImpermanentParents { parents: NEBTreeSet<ChangeId> },
    /// The title is too long to read at a glance in the lists and messages that name the change.
    LongTitle { length: usize },
    // TODO-someday(joel): perhaps this should be made impossible by inserting a trivial ancestor?
    /// The change's parents share no ancestor, so they could never coalesce into one to land into.
    NoCommonAncestor { parents: NEBTreeSet<ChangeId> },
    /// You do not own the change.
    NonOwner { you: Identity, owners: BTreeSet<Identity> },
    /// A parent should not be archived while its children are still open
    OpenChildren { children: NEBTreeSet<ChangeId> },
    /// The change would be left with no owners to shepherd it.
    Ownerless,
    /// A parent to be merged in holds conflict markers, which would come along.
    ParentConflicted { parent: ChangeId, files: NEBTreeSet<RepoPath> },
    /// The change would be left with no parent to land into.
    Parentless,
    /// Parent has outstanding review obligations, such that landing would duplicate review
    ParentUnreviewed { parent: ChangeId, reviewers: NEBTreeSet<Identity> },
    /// The change was marked permanent, meant never to be archived.
    Permanent,
    /// Owners other than you would be removed, and may lose track of the change.
    RemovesOthers { owners: NEBTreeSet<Identity> },
    /// The id chosen for a new change is so short that another device may well choose it too, and
    /// changes with one id have their logs merged.
    ShortId { id: ChangeId },
    /// A workspace has changes not yet committed, which deleting it would forget.
    Uncommitted { workspace: WorkspaceId },
    /// Owners have not endorsed the change, so it is not ready to land.
    Unendorsed { owners: NEBTreeSet<Identity> },
    /// Fixing the parents would change them: some are archived, or already an ancestor of another.
    UnfixedParents { fixed: BTreeSet<ChangeId> },
    /// Submodules of a workspace hold commits on no remote, which deleting it would lose.
    UnpushedSubmodules { submodules: NEBTreeSet<RepoPath> },
    /// Review obligations have not been satisfied, so it is not ready to land.
    Unreviewed { reviewers: NEBTreeSet<Identity> },
}

/// `a, b, c`.
fn joined(items: impl IntoIterator<Item: fmt::Display>) -> String {
    items.into_iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", ")
}

impl Safeguard {
    /// Why this refuses, calling each change it names what `called` says.
    pub fn message<E>(&self, called: impl Fn(&ChangeIdRef) -> Result<String, E>) -> Result<String, E> {
        let all = |changes: &mut dyn Iterator<Item = &ChangeId>| -> Result<String, E> {
            Ok(joined(changes.map(|change| called(change)).collect::<Result<Vec<_>, E>>()?))
        };
        Ok(match self {
            Self::BaseMoves { removed } => {
                format!("its diff would take in the work of {}", all(&mut removed.iter())?)
            }
            Self::BrokenObligations { files } => format!("broken obligations in {}", joined(files)),
            Self::Conflicted { files } => format!("conflicts in {}", joined(files)),
            Self::FewOwners { owners, minimum } => {
                format!("it has fewer owners ({owners}) than the {minimum} it is to have")
            }
            Self::ImpermanentParents { parents } => {
                format!("parents not permanent: {}", all(&mut parents.iter())?)
            }
            Self::LongTitle { length } => {
                format!("its title is {length} characters, over {MAX_TITLE}; detail belongs in the description")
            }
            Self::NoCommonAncestor { parents } => {
                format!("{} share no ancestor, so it could never land", all(&mut parents.iter())?)
            }
            Self::NonOwner { you, owners } => match owners.is_empty() {
                true => format!("you ({you}) are not an owner (it has no owners)"),
                false => format!("you ({you}) are not an owner (owners: {})", joined(owners)),
            },
            Self::OpenChildren { children } => {
                format!("children still landing into it: {}", all(&mut children.iter())?)
            }
            Self::Ownerless => "it would have no owners".to_owned(),
            Self::ParentConflicted { parent, files } => {
                format!("{} has conflicts in {}", called(parent)?, joined(files))
            }
            Self::Parentless => "it would have nowhere to land".to_owned(),
            Self::ParentUnreviewed { parent, reviewers } => {
                format!("files of {} left to review by: {}", called(parent)?, joined(reviewers))
            }
            Self::Permanent => "it is permanent".to_owned(),
            Self::RemovesOthers { owners } => format!("{} would no longer own it", joined(owners)),
            Self::ShortId { id } => {
                format!("{id} is under {MIN_CHOSEN_ID} characters, so may be chosen twice; leave it to be generated")
            }
            Self::Uncommitted { workspace } => format!("workspace {workspace} has uncommitted changes"),
            Self::Unendorsed { owners } => format!("owners not yet endorsed: {}", joined(owners)),
            Self::UnfixedParents { fixed } => match fixed.is_empty() {
                true => "its parents need fixing, to none".to_owned(),
                false => format!("its parents need fixing, to {}", all(&mut fixed.iter())?),
            },
            Self::UnpushedSubmodules { submodules } => format!("unpushed commits in {}", joined(submodules)),
            Self::Unreviewed { reviewers } => format!("files left to review by: {}", joined(reviewers)),
        })
    }
}

/// Changes by their ids; see [`Safeguard::message`] to call them otherwise.
impl fmt::Display for Safeguard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(|change| Ok::<_, fmt::Error>(change.to_string()))?)
    }
}
