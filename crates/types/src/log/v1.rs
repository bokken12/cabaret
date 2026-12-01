//! The first format of log commit, which names no format.

use serde::{Deserialize, Serialize};
use strum::VariantNames;

use crate::{Reviewing, RevisionId, change_id::ChangeId, identity::Identity, repo_path::RepoPath};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, VariantNames)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
#[strum(serialize_all = "kebab-case")]
pub enum Action {
    AddOwner { owner: Identity },
    AddParent { parent: ChangeId },
    Endorse { endorser: Identity },
    // TODO-someday(joel): `files: NEBTreeSet<RepoPath>`
    Forget { reviewer: Identity, file: RepoPath },
    Mark { reviewer: Identity, file: RepoPath, revision: RevisionId },
    RemoveOwner { owner: Identity },
    RemoveParent { parent: ChangeId },
    SetArchived { archived: bool },
    SetPermanent { permanent: bool },
    SetReviewing { reviewing: Reviewing },
    SetTitle { title: Option<String> },
    Unendorse { endorser: Identity },
}
