//! What reading commits and trees gives, which cannot change, kept to be asked for again.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

use cabaret_types::{ChangedFile, RepoPath, Result, RevisionId, Todo, TreeId};

/// The most answers a [`Memo`] keeps, so that a long-lived process does not grow without end.
const CAPACITY: usize = 4096;

/// The answers of one pure function by its arguments.
pub struct Memo<K, V>(Mutex<BTreeMap<K, Arc<V>>>);

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self { Self(Mutex::default()) }
}

impl<K: Ord, V> Memo<K, V> {
    /// The answer for `key`, worked out by `f` unless kept. Two threads asking at once may both
    /// work it out, rather than one wait on the other. Failures are not kept.
    pub fn get(&self, key: K, f: impl FnOnce() -> Result<V>) -> Result<Arc<V>> {
        if let Some(kept) = self.0.lock().expect("no holder panics").get(&key) {
            return Ok(Arc::clone(kept));
        }
        let value = Arc::new(f()?);
        let mut kept = self.0.lock().expect("no holder panics");
        if kept.len() >= CAPACITY {
            kept.clear();
        }
        kept.insert(key, Arc::clone(&value));
        Ok(value)
    }
}

/// The answers a [`Store`](super::Store) keeps across its transactions.
#[derive(Default)]
pub struct Memos {
    /// The files changed from one tree to another.
    pub changed_files: Memo<(TreeId, TreeId), Vec<ChangedFile>>,
    /// The files a tip leaves conflicted, given the tips of its parents.
    pub conflicted_files: Memo<(RevisionId, BTreeSet<RevisionId>), BTreeSet<RepoPath>>,
    /// The `TODO`s added from a base to a tip.
    pub added_todos: Memo<(RevisionId, RevisionId), Vec<Todo>>,
}
