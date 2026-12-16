//! The third format of log commit, which adds the recording of a land.

use std::collections::BTreeSet;

use nonempty_collections::NEBTreeSet;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use strum::VariantNames;

use crate::{Reviewing, RevisionId, change_id::ChangeId, identity::Identity, log::v2, repo_path::RepoPath};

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

fn deserialize_bases<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NEBTreeSet<RevisionId>, D::Error> {
    NEBTreeSet::try_from_set(BTreeSet::deserialize(deserializer)?).ok_or_else(|| D::Error::custom("a land has bases"))
}

impl From<v2::Action> for Action {
    fn from(action: v2::Action) -> Self {
        match action {
            v2::Action::AddOwner { owner } => Self::AddOwner { owner },
            v2::Action::AddParent { parent } => Self::AddParent { parent },
            v2::Action::Endorse { endorser } => Self::Endorse { endorser },
            v2::Action::Forget { reviewer, file } => Self::Forget { reviewer, file },
            v2::Action::Mark { reviewer, file, revision } => Self::Mark { reviewer, file, revision },
            v2::Action::RemoveOwner { owner } => Self::RemoveOwner { owner },
            v2::Action::RemoveParent { parent } => Self::RemoveParent { parent },
            v2::Action::SetArchived { archived } => Self::SetArchived { archived },
            v2::Action::SetDescription { description } => Self::SetDescription { description },
            v2::Action::SetPermanent { permanent } => Self::SetPermanent { permanent },
            v2::Action::SetReviewing { reviewing } => Self::SetReviewing { reviewing },
            v2::Action::SetTitle { title } => Self::SetTitle { title },
            v2::Action::Unendorse { endorser } => Self::Unendorse { endorser },
        }
    }
}
