//! The second format of log commit, which adds the forge's setting of a description.

use serde::{Deserialize, Serialize};
use strum::VariantNames;

use crate::{Reviewing, RevisionId, change_id::ChangeId, identity::Identity, log::v1, repo_path::RepoPath};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, VariantNames)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
#[strum(serialize_all = "kebab-case")]
pub enum Action {
    AddOwner {
        owner: Identity,
    },
    AddParent {
        parent: ChangeId,
    },
    Endorse {
        endorser: Identity,
    },
    // TODO-someday(joel): `files: NEBTreeSet<RepoPath>`
    Forget {
        reviewer: Identity,
        file: RepoPath,
    },
    Mark {
        reviewer: Identity,
        file: RepoPath,
        revision: RevisionId,
    },
    RemoveOwner {
        owner: Identity,
    },
    RemoveParent {
        parent: ChangeId,
    },
    SetArchived {
        archived: bool,
    },
    /// What a forge change's description was set to, taken only by a forge event. Among
    /// Cabaret's own writers a description is a file merged as text, see `cabaret-transaction`.
    SetDescription {
        description: Option<String>,
    },
    SetPermanent {
        permanent: bool,
    },
    SetReviewing {
        reviewing: Reviewing,
    },
    SetTitle {
        title: Option<String>,
    },
    Unendorse {
        endorser: Identity,
    },
}

impl From<v1::Action> for Action {
    fn from(action: v1::Action) -> Self {
        match action {
            v1::Action::AddOwner { owner } => Self::AddOwner { owner },
            v1::Action::AddParent { parent } => Self::AddParent { parent },
            v1::Action::Endorse { endorser } => Self::Endorse { endorser },
            v1::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v1::Action::Mark { reviewer, file, revision } => Self::Mark { reviewer, file, revision },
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
