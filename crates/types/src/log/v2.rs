//! The second format of log commit, named `2`: marking and forgetting each take all their files
//! at once.

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Serialize};
use strum::VariantNames;

use super::v1;
use crate::{Reviewing, RevisionId, change_id::ChangeId, identity::Identity, repo_path::RepoPath};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, VariantNames)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
#[strum(serialize_all = "kebab-case")]
pub enum Action {
    AddOwner { owner: Identity },
    AddParent { parent: ChangeId },
    Endorse { endorser: Identity },
    Forget { reviewer: Identity, files: NEBTreeSet<RepoPath> },
    Mark { reviewer: Identity, files: NEBTreeSet<RepoPath>, revision: RevisionId },
    RemoveOwner { owner: Identity },
    RemoveParent { parent: ChangeId },
    SetArchived { archived: bool },
    SetPermanent { permanent: bool },
    SetReviewing { reviewing: Reviewing },
    SetTitle { title: Option<String> },
    Unendorse { endorser: Identity },
}

impl From<v1::Action> for Action {
    fn from(action: v1::Action) -> Self {
        match action {
            v1::Action::AddOwner { owner } => Self::AddOwner { owner },
            v1::Action::AddParent { parent } => Self::AddParent { parent },
            v1::Action::Endorse { endorser } => Self::Endorse { endorser },
            v1::Action::Forget { reviewer, file } => Self::Forget { reviewer, files: NEBTreeSet::new(file) },
            v1::Action::Mark { reviewer, file, revision } => {
                Self::Mark { reviewer, files: NEBTreeSet::new(file), revision }
            }
            v1::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v1::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v1::Action::SetArchived { archived } => Self::SetArchived { archived },
            v1::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v1::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v1::Action::SetTitle { title } => Self::SetTitle { title },
            v1::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}
