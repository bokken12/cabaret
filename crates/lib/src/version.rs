//! Telling cheaply whether what a page shows may have changed.

use std::hash::{DefaultHasher, Hash, Hasher};

use cabaret_types::{ChangeIdRef, Result};
use serde::Serialize;
use ts_rs::TS;

use crate::{Cabaret, concerns::Freshness, transaction::Transaction};

/// Of the refs something is read from: while they stay, so does it, but for uncommitted work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct Version(String);

/// How things stand, for whoever has read them before.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Latest {
    pub version: Version,
    pub synced: Freshness,
}

impl Cabaret {
    /// Of `change_id` and its parents, or of every change. What is then read is no older.
    pub fn version(&self, change_id: Option<&ChangeIdRef>) -> Result<Version> {
        let mut hasher = DefaultHasher::new();
        self.store.query(|txn| match change_id {
            Some(change_id) => {
                hash_change(txn, change_id, &mut hasher)?;
                txn.logged(change_id)?.parents.iter().try_for_each(|parent| hash_change(txn, parent, &mut hasher))
            }
            None => {
                for prefix in ["refs/heads/", "refs/remotes/origin/", ChangeIdRef::LOG_REF_PREFIX] {
                    for reference in txn.repo.references()?.prefixed(prefix)? {
                        let reference = reference?;
                        reference.name().as_bstr().hash(&mut hasher);
                        reference.target().hash(&mut hasher);
                    }
                }
                Ok(())
            }
        })?;
        Ok(Version(format!("{:016x}", hasher.finish())))
    }

    /// [`Self::version`] as it now is.
    pub fn latest(&self, change_id: Option<&ChangeIdRef>) -> Result<Latest> {
        Ok(Latest { version: self.version(change_id)?, synced: self.freshness()? })
    }
}

fn hash_change(txn: &Transaction<'_>, change_id: &ChangeIdRef, hasher: &mut DefaultHasher) -> Result<()> {
    for name in [change_id.log_ref(), change_id.branch_ref(), change_id.origin_branch_ref()] {
        txn.pointed(&name)?.map(gix::ObjectId::from).hash(hasher);
    }
    Ok(())
}
