//! The sixth format of log commit, which adds what a forge's own review says: who opened a forge
//! change, and a review of the whole change at once.

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Serialize, Serializer};
use strum::VariantNames;

use crate::{
    Reviewing, RevisionId,
    change_id::ChangeId,
    identity::Identity,
    log::{v3, v5},
    repo_path::RepoPath,
};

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
        #[serde(serialize_with = "serialize_bases", deserialize_with = "v3::deserialize_bases")]
        bases: NEBTreeSet<RevisionId>,
        commit: RevisionId,
    },
    Mark {
        reviewer: Identity,
        file: RepoPath,
        revision: RevisionId,
    },
    /// That `reviewer` reviewed every file of the change as of `revision`, as a forge's approval
    /// says; taken only by a forge event.
    MarkAll {
        reviewer: Identity,
        revision: RevisionId,
    },
    /// That `change` landed in this one as `commit`, taken by whoever records that land.
    Receive {
        change: ChangeId,
        commit: RevisionId,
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
    /// Who opened the change's forge change, taken only by a forge event.
    SetForgeAuthor {
        author: Identity,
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

fn serialize_bases<S: Serializer>(bases: &NEBTreeSet<RevisionId>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(bases)
}

impl From<v5::Action> for Action {
    fn from(action: v5::Action) -> Self {
        match action {
            v5::Action::AddOwner { owner } => Self::AddOwner { owner },
            v5::Action::AddParent { parent } => Self::AddParent { parent },
            v5::Action::Dequeue { reason } => Self::Dequeue { reason },
            v5::Action::Endorse { endorser } => Self::Endorse { endorser },
            v5::Action::Enqueue => Self::Enqueue,
            v5::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v5::Action::Land { revision, bases, commit } => Self::Land { revision, bases, commit },
            v5::Action::Mark { reviewer, file, revision } => Self::Mark { reviewer, file, revision },
            v5::Action::Receive { change, commit } => Self::Receive { change, commit },
            v5::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v5::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v5::Action::SetArchived { archived } => Self::SetArchived { archived },
            v5::Action::SetDescription { description } => Self::SetDescription { description },
            v5::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v5::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v5::Action::SetTitle { title } => Self::SetTitle { title },
            v5::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}
