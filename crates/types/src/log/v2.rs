//! The second format of log commit: an archive records where it left the change.

use std::collections::BTreeSet;

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use strum::VariantNames;

use super::v1;
use crate::{Reviewing, RevisionId, change_id::ChangeId, identity::Identity, repo_path::RepoPath};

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
    /// That the change was archived with its branch at `tip`, which is its tip for as long as it
    /// stays so: its branch need not outlive it.
    Archive {
        tip: RevisionId,
    },
    /// That the change was archived, by a Cabaret that did not record where. Only read from the
    /// first format: nothing stores it.
    #[serde(skip)]
    ArchiveTipless,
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
        #[serde(serialize_with = "serialize_bases", deserialize_with = "deserialize_bases")]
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
    Unarchive,
    Unendorse {
        endorser: Identity,
    },
}

fn serialize_bases<S: Serializer>(bases: &NEBTreeSet<RevisionId>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(bases)
}

fn deserialize_bases<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NEBTreeSet<RevisionId>, D::Error> {
    NEBTreeSet::try_from_set(BTreeSet::deserialize(deserializer)?).ok_or_else(|| D::Error::custom("a land has bases"))
}

impl From<v1::Action> for Action {
    fn from(action: v1::Action) -> Self {
        match action {
            v1::Action::AddOwner { owner } => Self::AddOwner { owner },
            v1::Action::AddParent { parent } => Self::AddParent { parent },
            v1::Action::Dequeue { reason } => Self::Dequeue { reason },
            v1::Action::Endorse { endorser } => Self::Endorse { endorser },
            v1::Action::Enqueue => Self::Enqueue,
            v1::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v1::Action::Land { revision, bases, commit } => Self::Land { revision, bases, commit },
            v1::Action::Mark { reviewer, file, revision } => Self::Mark { reviewer, file, revision },
            v1::Action::MarkAll { reviewer, revision } => Self::MarkAll { reviewer, revision },
            v1::Action::Receive { change, commit } => Self::Receive { change, commit },
            v1::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v1::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v1::Action::SetArchived { archived: true } => Self::ArchiveTipless,
            v1::Action::SetArchived { archived: false } => Self::Unarchive,
            v1::Action::SetDescription { description } => Self::SetDescription { description },
            v1::Action::SetForgeAuthor { author } => Self::SetForgeAuthor { author },
            v1::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v1::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v1::Action::SetTitle { title } => Self::SetTitle { title },
            v1::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}
