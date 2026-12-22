//! The third format of log commit: a land records what it was into, and a forge event which forge
//! change it is of and its place there.

use std::collections::BTreeSet;

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use strum::VariantNames;

use super::{EventPlace, RecordedEvent, v2};
use crate::{
    ForgeChangeId, ForgeEventId, Reviewing, RevisionId, change_id::ChangeId, identity::Identity, repo_path::RepoPath,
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
    /// That the change was archived with its branch at `tip`, which the log keeps from then on;
    /// `None` where whoever wrote it did not know, as of a forge closing a change unlanded.
    Archive {
        tip: Option<RevisionId>,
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
    /// that was measured against, and `commit` what landed it in `into`, which is `None` only where
    /// an earlier format did not say.
    Land {
        revision: RevisionId,
        #[serde(serialize_with = "serialize_bases", deserialize_with = "deserialize_bases")]
        bases: NEBTreeSet<RevisionId>,
        commit: RevisionId,
        #[serde(skip_serializing_if = "Option::is_none")]
        into: Option<ChangeId>,
    },
    Mark {
        reviewer: Identity,
        file: RepoPath,
        revision: RevisionId,
        /// The commit that made the land this is review of the change as left by; `None` for
        /// review of the change as it was.
        #[serde(skip_serializing_if = "Option::is_none")]
        land: Option<RevisionId>,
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
    /// Cabaret's own writers a description is a file merged as text, see `cabaret-lib`.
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

impl From<v2::Action> for Action {
    fn from(action: v2::Action) -> Self {
        match action {
            v2::Action::AddOwner { owner } => Self::AddOwner { owner },
            v2::Action::AddParent { parent } => Self::AddParent { parent },
            v2::Action::Archive { tip } => Self::Archive { tip },
            v2::Action::Dequeue { reason } => Self::Dequeue { reason },
            v2::Action::Endorse { endorser } => Self::Endorse { endorser },
            v2::Action::Enqueue => Self::Enqueue,
            v2::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v2::Action::Land { revision, bases, commit } => Self::Land { revision, bases, commit, into: None },
            v2::Action::Mark { reviewer, file, revision, land } => Self::Mark { reviewer, file, revision, land },
            v2::Action::MarkAll { reviewer, revision } => Self::MarkAll { reviewer, revision },
            v2::Action::Receive { change, commit } => Self::Receive { change, commit },
            v2::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v2::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v2::Action::SetDescription { description } => Self::SetDescription { description },
            v2::Action::SetForgeAuthor { author } => Self::SetForgeAuthor { author },
            v2::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v2::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v2::Action::SetTitle { title } => Self::SetTitle { title },
            v2::Action::Unarchive => Self::Unarchive,
            v2::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}

/// How a log commit names the forge event it records.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Event {
    id: ForgeEventId,
    forge_change: ForgeChangeId,
    nth: u32,
}

impl Event {
    pub fn new(id: ForgeEventId, EventPlace { forge_change, nth }: EventPlace) -> Self {
        Self { id, forge_change, nth }
    }
}

impl From<Event> for RecordedEvent {
    fn from(Event { id, forge_change, nth }: Event) -> Self {
        Self { id, place: Some(EventPlace { forge_change, nth }) }
    }
}
