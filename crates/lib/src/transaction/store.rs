use std::{
    collections::BTreeSet,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use cabaret_types::{Actor, ChangeIdRef, Result, RevisionId, log::ForgeEvent, safeguard::SafeguardKind};
use gix::{
    ThreadSafeRepository,
    fs::SharedPermissions,
    lock::{Marker, acquire::Fail},
    refs::{
        Target,
        transaction::{Change as RefChange, LogChange, PreviousValue, RefEdit, RefLog},
    },
};

use super::{Change, Transaction, VirtualMerges, Workspace, log};

/// A change in a transaction's write set. A change that is only read still goes here: there is
/// no read mode, and declaring it keeps it from moving underneath the transaction. Moving a branch
/// leaves the files of a workspace holding it where they were; see [`Change::follow`].
pub enum ChangeOp<'a> {
    // TODO(joel): convert tuple-struct to named?
    Update(&'a ChangeIdRef),
    /// Move the change's branch from wherever it points, even for a change that archiving left
    /// elsewhere, which is then read as the open one that branch would make it.
    Branch(&'a ChangeIdRef),
    /// Make the change's branch, whatever its log already holds.
    Insert {
        id: &'a ChangeIdRef,
        tip: RevisionId,
    },
    /// Write the change's log alone, reading it as though its branch were at `tip`. The branch is
    /// left be, wherever it is and whether or not there is one.
    Log {
        id: &'a ChangeIdRef,
        tip: RevisionId,
    },
}

impl<'a> ChangeOp<'a> {
    fn id(&self) -> &'a ChangeIdRef {
        match self {
            ChangeOp::Update(id) | ChangeOp::Branch(id) | ChangeOp::Insert { id, .. } | ChangeOp::Log { id, .. } => id,
        }
    }

    /// The change before the transaction. An insert refuses an id whose branch exists: gix's
    /// `MustNotExist` lets a ref be rewritten to the value it already has, which would pass
    /// creating a change twice off as a success.
    fn before<'txn>(&self, txn: &'txn Transaction<'txn>) -> Result<Change<'txn>> {
        match self {
            ChangeOp::Update(id) => Ok(txn.change(id)?.clone()),
            ChangeOp::Branch(id) => {
                Change::fold(txn, id, txn.branch(id)?.ok_or_else(|| format!("{id} has no branch"))?)
            }
            ChangeOp::Insert { id, .. } if txn.repo.try_find_reference(&id.branch_ref())?.is_some() => {
                Err(format!("{id} already exists"))?
            }
            ChangeOp::Insert { id, tip } | ChangeOp::Log { id, tip } => Change::fold(txn, id, *tip),
        }
    }
}

/// How long a transaction waits for another's locks before giving up; a lock older than this
/// was most likely left behind by a killed process.
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// A repository together with the directory its transactions lock changes in.
pub struct Store {
    pub repo: ThreadSafeRepository,
    /// Who its transactions act as.
    pub actor: Actor,
    /// Under the common dir, so every workspace of the repository shares the same locks.
    pub locks: PathBuf,
    pub virtual_merges: Arc<VirtualMerges>,
}

impl From<ThreadSafeRepository> for Store {
    fn from(repo: ThreadSafeRepository) -> Self {
        let locks = repo.to_thread_local().common_dir().join("cabaret").join("locks");
        Self { repo, actor: Actor::default(), locks, virtual_merges: Arc::default() }
    }
}

impl Store {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> { Ok(ThreadSafeRepository::discover(dir)?.into()) }

    /// Every write takes a lock first, so refusing a viewer theirs keeps anything from being written as them.
    fn check_writes(&self) -> Result<()> {
        match &self.actor {
            Actor::Committer | Actor::Authenticated(_) => Ok(()),
            Actor::Viewer(viewer) => Err(format!("nothing can be changed while viewing as {viewer}"))?,
        }
    }

    /// Take the lock of each of `ids`, in a fixed order to avoid deadlock. A change's lock covers
    /// both its log and its branch.
    fn lock<'a>(&self, ids: impl IntoIterator<Item = &'a ChangeIdRef>) -> Result<Vec<Marker>> {
        let mut unique = BTreeSet::new();
        for id in ids {
            if !unique.insert(id) {
                Err("cannot declare the same change twice")?;
            }
        }
        if !unique.is_empty() {
            self.check_writes()?;
        }
        let dir = self.locks.join("change");
        let mut locks = Vec::with_capacity(unique.len());
        for id in unique {
            let mode = Fail::AfterDurationWithBackoff(LOCK_TIMEOUT);
            // TODO-someday(joel): sanitize string representation
            locks.push(Marker::acquire_to_hold_resource(
                dir.join(id.to_string()),
                mode,
                Some(dir.clone()),
                SharedPermissions::Umask,
            )?);
        }
        Ok(locks)
    }

    /// Wait for a turn to sync, which lasts until the file is dropped. The system holds this lock, so
    /// it goes with its process, however long a sync takes or however it ends.
    pub fn lock_sync(&self) -> Result<File> {
        self.check_writes()?;
        fs::create_dir_all(&self.locks)?;
        let file = File::create(self.locks.join("sync"))?;
        file.lock()?;
        Ok(file)
    }

    /// Run `f` against a fresh context and record what it changed; if `f` fails, as when
    /// refused, nothing is recorded.
    ///
    /// The context lives only for this call. `f` is quantified over the context's lifetime, so
    /// nothing it is handed (the context, its own mutable changes) can be returned: `T` cannot name
    /// `'txn`. Inside, `txn.change` is committed state and the array is in-flight state; an
    /// in-flight change's own methods see its fields and reach other changes through the context.
    ///
    /// Workspaces have no locks of their own: a workspace's files and HEAD are guarded by the
    /// lock of the change it holds, so `f` declares that change, checks the workspace still holds
    /// it, and writes with [`Transaction::defer`].
    pub fn transact_<T, F>(&self, allow: &BTreeSet<SafeguardKind>, ops: &[ChangeOp<'_>], f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Change<'txn>]) -> Result<T>,
    {
        let locks = self.lock(ops.iter().map(ChangeOp::id))?;
        let repo = self.repo.to_thread_local();
        // TODO(joel): retry on ref contention instead of surfacing it
        let txn = Transaction::new(repo, &self.virtual_merges, &self.actor, locks, allow);

        let before = ops.iter().map(|op| op.before(&txn)).collect::<Result<Vec<_>>>()?;
        let mut changes = before.clone();

        let out = f(&txn, &mut changes)?;

        txn.confirm()?;

        // Every log and branch lands in one ref transaction, so a partial write cannot be observed.
        let mut edits = Vec::new();
        for ((op, before), change) in ops.iter().zip(&before).zip(&changes) {
            edits.extend(change.write()?);
            let (expected, message) = match op {
                ChangeOp::Insert { .. } => (PreviousValue::MustNotExist, "cabaret: create"),
                _ if change.tip == before.tip => continue,
                ChangeOp::Update(id) | ChangeOp::Branch(id) => {
                    let expected = match txn.branch(id)? {
                        Some(_) => PreviousValue::MustExistAndMatch(Target::Object(before.tip.0)),
                        // Read from origin's until now, when it first has something origin lacks.
                        None => PreviousValue::MustNotExist,
                    };
                    (expected, "cabaret: update")
                }
                ChangeOp::Log { id, .. } => panic!("{id} was declared for its log, so its branch cannot move"),
            };
            edits.push(RefEdit {
                change: RefChange::Update {
                    log: LogChange { mode: RefLog::AndReference, force_create_reflog: false, message: message.into() },
                    expected,
                    new: Target::Object(change.tip.0),
                },
                name: change.id().branch_ref(),
                deref: false,
            });
        }
        // A workspace can name a branch before it exists, as a new repository's does until its
        // first sync; the branch's files are then its to hold.
        let mut born = Vec::new();
        for (op, change) in ops.iter().zip(&changes) {
            if let ChangeOp::Insert { .. } = op
                && let Some(workspace) = change.workspace()?
            {
                let workspace = Workspace::load(&txn, workspace.to_ref())?;
                workspace.check_unoccupied(change.tip)?;
                born.push((workspace, change.tip));
            }
        }
        let committed = !edits.is_empty();
        if committed {
            txn.repo.edit_references(edits)?;
        }
        // Nothing below can be undone or refused: the refs are written. Workspaces are written
        // here, so that a failed transaction leaves them behind rather than ahead of it.
        let follow_up = || -> Result<()> {
            txn.run_deferred()?;
            for (workspace, tip) in born {
                workspace.populate(tip)?;
            }
            Ok(())
        };
        match follow_up() {
            Err(error) if committed => Err(format!("recorded, but what follows it failed: {error:?}"))?,
            followed => followed?,
        }
        Ok(out)
    }

    /// Equivalent to `transact_` but with const sizes
    pub fn transact<const N: usize, T, F>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        ops: &[ChangeOp<'_>; N],
        f: F,
    ) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Change<'txn>; N]) -> Result<T>,
    {
        self.transact_(allow, ops, |txn, changes| f(txn, changes.try_into().expect("one change per op")))
    }

    pub fn query<T, F>(&self, f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>) -> Result<T>,
    {
        self.transact(&BTreeSet::new(), &[], |txn, []| f(txn))
    }

    // TODO(joel): think about this?
    /// Move or delete a ref of `id`'s by the edit `f` makes, if any. A transaction of its own: such
    /// an edit joins or drops what is kept elsewhere rather than taking actions now, so no in-flight
    /// change can express it, and the change may have no branch yet.
    fn edit_log(
        &self,
        id: &ChangeIdRef,
        f: impl for<'txn> FnOnce(&'txn Transaction<'txn>) -> Result<Option<RefEdit>>,
    ) -> Result<()> {
        let allow = BTreeSet::new();
        let repo = self.repo.to_thread_local();
        let txn = Transaction::new(repo, &self.virtual_merges, &self.actor, self.lock([id])?, &allow);
        if let Some(edit) = f(&txn)? {
            txn.repo.edit_reference(edit)?;
        }
        Ok(())
    }

    /// Bring `id`'s log up to date with origin's; see [`log::merge_origin`].
    pub fn merge_origin_log(&self, id: &ChangeIdRef) -> Result<()> {
        self.edit_log(id, |txn| log::merge_origin(txn, id))
    }

    /// Bring `id`'s log level with origin's archive; see [`log::merge_archived`].
    pub fn merge_archived_log(&self, id: &ChangeIdRef) -> Result<()> {
        self.edit_log(id, |txn| log::merge_archived(txn, id))
    }

    /// Delete the branch of `id` here if origin's has all of it and no workspace holds it, so that
    /// it is not left behind to be merged with whatever origin's becomes.
    pub fn drop_level_branch(&self, id: &ChangeIdRef) -> Result<()> {
        self.edit_log(id, |txn| {
            let (Some(here), Some(there)) = (txn.branch(id)?, txn.origin_branch(id)?) else { return Ok(None) };
            let kept = !txn.is_predecessor(here, there)? || txn.workspace_holding(id)?.is_some();
            Ok((!kept).then(|| log::delete(id.branch_ref(), here.0)))
        })
    }

    /// Delete the branch of `id`, whose log only origin's archive has, unless a workspace holds it
    /// or it has work the archive does not keep.
    pub fn drop_archived_branch(&self, id: &ChangeIdRef) -> Result<()> {
        self.edit_log(id, |txn| {
            let logged = txn.logged(id)?;
            let kept = !logged.archived || logged.archive_tip.is_none() || txn.workspace_holding(id)?.is_some();
            Ok(txn.branch(id)?.filter(|_| !kept).map(|branch| log::delete(id.branch_ref(), branch.0)))
        })
    }

    /// Record in `id`'s log those of `events` it does not yet hold; see [`log::import`].
    pub fn import_forge_events(&self, id: &ChangeIdRef, events: &[ForgeEvent]) -> Result<()> {
        self.edit_log(id, |txn| log::import(txn, id, events))
    }

    pub fn update<T, F>(&self, allow: &BTreeSet<SafeguardKind>, id: &ChangeIdRef, f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut Change<'txn>) -> Result<T>,
    {
        self.transact(allow, &[ChangeOp::Update(id)], |txn, [change]| f(txn, change))
    }
}
