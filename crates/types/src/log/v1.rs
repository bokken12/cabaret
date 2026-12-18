//! The first format of log commit, which names no format.

use std::collections::BTreeSet;

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use strum::VariantNames;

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

fn deserialize_bases<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NEBTreeSet<RevisionId>, D::Error> {
    NEBTreeSet::try_from_set(BTreeSet::deserialize(deserializer)?).ok_or_else(|| D::Error::custom("a land has bases"))
}
