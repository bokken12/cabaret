//! The fourth format of log commit, which adds a forge's queueing of a land.

use nonempty_collections::NEBTreeSet;
use serde::Deserialize;

use crate::{Reviewing, RevisionId, change_id::ChangeId, identity::Identity, log::v3, repo_path::RepoPath};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Action {
    AddOwner {
        owner: Identity,
    },
    AddParent {
        parent: ChangeId,
    },
    /// That the change's forge dropped it from its merge queue unlanded, with the forge's word
    /// for why; taken only by a forge event.
    Dequeue {
        reason: Option<String>,
    },
    Endorse {
        endorser: Identity,
    },
    /// That the change's forge queued it to land; taken only by a forge event.
    Enqueue,
    // TODO-someday(joel): `files: NEBTreeSet<RepoPath>`
    Forget {
        reviewer: Identity,
        file: RepoPath,
    },
    /// That the change landed, taken by the land itself: `revision` is its tip then, `bases` what
    /// that was measured against, and `commit` what landed it in its parent.
    Land {
        revision: RevisionId,
        #[serde(deserialize_with = "v3::deserialize_bases")]
        bases: NEBTreeSet<RevisionId>,
        commit: RevisionId,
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

impl From<v3::Action> for Action {
    fn from(action: v3::Action) -> Self {
        match action {
            v3::Action::AddOwner { owner } => Self::AddOwner { owner },
            v3::Action::AddParent { parent } => Self::AddParent { parent },
            v3::Action::Endorse { endorser } => Self::Endorse { endorser },
            v3::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v3::Action::Land { revision, bases, commit } => Self::Land { revision, bases, commit },
            v3::Action::Mark { reviewer, file, revision } => Self::Mark { reviewer, file, revision },
            v3::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v3::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v3::Action::SetArchived { archived } => Self::SetArchived { archived },
            v3::Action::SetDescription { description } => Self::SetDescription { description },
            v3::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v3::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v3::Action::SetTitle { title } => Self::SetTitle { title },
            v3::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}
