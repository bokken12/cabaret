<<<<<<< log-forge-review
//! The fifth format of log commit, which adds what a forge's own review says: who opened a forge
//! change, and a review of the whole change at once.

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Serialize, Serializer};
use strum::VariantNames;

use crate::{
    Reviewing, RevisionId,
    change_id::ChangeId,
    identity::Identity,
    log::{v3, v4},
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
    /// That `reviewer` reviewed every file of the change as `revision` has it, as a forge's
    /// approval says; taken only by a forge event. It stands in for whatever they marked before.
    MarkAll {
        reviewer: Identity,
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
    /// Who opened the change's forge change, having written it there; taken only by a forge event.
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

impl From<v4::Action> for Action {
    fn from(action: v4::Action) -> Self {
        match action {
            v4::Action::AddOwner { owner } => Self::AddOwner { owner },
            v4::Action::AddParent { parent } => Self::AddParent { parent },
            v4::Action::Dequeue { reason } => Self::Dequeue { reason },
            v4::Action::Endorse { endorser } => Self::Endorse { endorser },
            v4::Action::Enqueue => Self::Enqueue,
            v4::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v4::Action::Land { revision, bases, commit } => Self::Land { revision, bases, commit },
            v4::Action::Mark { reviewer, file, revision } => Self::Mark { reviewer, file, revision },
            v4::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v4::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v4::Action::SetArchived { archived } => Self::SetArchived { archived },
            v4::Action::SetDescription { description } => Self::SetDescription { description },
            v4::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v4::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v4::Action::SetTitle { title } => Self::SetTitle { title },
            v4::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}
||||||| base
=======
//! The fifth format of log commit, which adds a change's record of what landed in it.

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Serialize, Serializer};
use strum::VariantNames;

use crate::{
    Reviewing, RevisionId,
    change_id::ChangeId,
    identity::Identity,
    log::{v3, v4},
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

impl From<v4::Action> for Action {
    fn from(action: v4::Action) -> Self {
        match action {
            v4::Action::AddOwner { owner } => Self::AddOwner { owner },
            v4::Action::AddParent { parent } => Self::AddParent { parent },
            v4::Action::Dequeue { reason } => Self::Dequeue { reason },
            v4::Action::Endorse { endorser } => Self::Endorse { endorser },
            v4::Action::Enqueue => Self::Enqueue,
            v4::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v4::Action::Land { revision, bases, commit } => Self::Land { revision, bases, commit },
            v4::Action::Mark { reviewer, file, revision } => Self::Mark { reviewer, file, revision },
            v4::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v4::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v4::Action::SetArchived { archived } => Self::SetArchived { archived },
            v4::Action::SetDescription { description } => Self::SetDescription { description },
            v4::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v4::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v4::Action::SetTitle { title } => Self::SetTitle { title },
            v4::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}
>>>>>>> main
