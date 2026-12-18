use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};

use cabaret_types::{
    Actor, ChangeId, ChangeIdRef, Result, RevisionId, WorkspaceId, WorkspaceIdRef, log::ForgeEvent,
    safeguard::SafeguardKind,
};
use gix::{
    Repository, ThreadSafeRepository,
    fs::SharedPermissions,
    lock::{Marker, acquire::Fail},
    refs::{
        Target,
        transaction::{Change as RefChange, LogChange, PreviousValue, RefEdit, RefLog},
    },
};

use crate::{
    change::Change,
    transaction::Transaction,
    workspace::{Head, Workspace},
};

pub enum WorkspaceOp<'a> {
    Update { id: WorkspaceIdRef<'a> },
    Insert { path: &'a Path, head: Head },
    Delete { id: WorkspaceIdRef<'a> },
}

impl WorkspaceOp<'_> {
    /// The change the workspace has checked out before the transaction; a new one holds none.
    fn held(&self, repo: &Repository) -> Result<Option<ChangeId>> {
        Ok(match self {
            WorkspaceOp::Update { id } | WorkspaceOp::Delete { id } => match Head::read(repo, *id)? {
                Head::Change(change) => Some(change),
                Head::Detached(_) => None,
            },
            WorkspaceOp::Insert { .. } => None,
        })
    }

    fn id(&self) -> Result<WorkspaceId> {
        match self {
            WorkspaceOp::Update { id } | WorkspaceOp::Delete { id } => Ok(id.into_owned()),
            WorkspaceOp::Insert { path, .. } => WorkspaceId::linked_at(path),
        }
    }

    /// The workspace before the transaction: as committed, or not yet made for an insert.
    fn before<'txn>(&self, txn: &'txn Transaction<'txn>) -> Result<Workspace<'txn>> {
        Ok(match self {
            WorkspaceOp::Update { id } | WorkspaceOp::Delete { id } => txn.workspace(*id)?.clone(),
            WorkspaceOp::Insert { path, head } => Workspace::new(txn, path, head.clone())?,
        })
    }
}

/// The revision `workspace`'s head is at as the transaction leaves it. Its change must be
/// declared, or it could move underneath the checkout, and must not be checked out elsewhere,
/// which git refuses too.
fn checkout_tip(workspace: &Workspace<'_>, changes: &[Change<'_>]) -> Result<RevisionId> {
    match &workspace.head {
        Head::Detached(revision) => Ok(*revision),
        Head::Change(id) => {
            let change = changes
                .iter()
                .find(|change| *change.id() == **id)
                .ok_or_else(|| format!("{id} must be declared to be checked out"))?;
            if let Some(holder) = change.workspace()?
                && holder != workspace.id()
            {
                Err(format!("{id} is already checked out in workspace {holder}"))?;
            }
            change.tip()
        }
    }
}

/// The revision `head` was at as committed.
fn committed_tip<'txn>(txn: &'txn Transaction<'txn>, head: &Head) -> Result<RevisionId> {
    match head {
        Head::Detached(revision) => Ok(*revision),
        Head::Change(id) => txn.change(id)?.tip(),
    }
}

/// How long a transaction waits for another's locks before giving up; a lock older than this
/// was most likely left behind by a killed process.
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// The independently lockable resources of a repository; each has its own directory of lock
/// files, named by the change or workspace they belong to. A change's lock covers both its log
/// and its branch.
#[derive(Clone, Copy, Debug)]
enum Resource {
    Change,
    Workspace,
}

impl Resource {
    fn dir_name(self) -> &'static str {
        match self {
            Resource::Change => "change",
            Resource::Workspace => "workspace",
        }
    }
}

/// A repository together with the directory its transactions lock resources in.
pub struct Store {
    pub repo: ThreadSafeRepository,
    /// Who its transactions act as.
    pub actor: Actor,
    /// Under the common dir, so every workspace of the repository shares the same locks.
    pub locks: PathBuf,
}

impl From<ThreadSafeRepository> for Store {
    fn from(repo: ThreadSafeRepository) -> Self {
        let locks = repo.to_thread_local().common_dir().join("cabaret").join("locks");
        Self { repo, actor: Actor::default(), locks }
    }
}

impl Store {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> { Ok(ThreadSafeRepository::discover(dir)?.into()) }

    /// Take the `resource` lock of each of `ids`, in a fixed order to avoid deadlock.
    fn lock<Id: Ord + fmt::Display>(
        &self,
        resource: Resource,
        ids: impl IntoIterator<Item = Id>,
    ) -> Result<Vec<Marker>> {
        let mut unique = BTreeSet::new();
        for id in ids {
            if !unique.insert(id) {
                Err(format!("cannot lock the same {} twice", resource.dir_name()))?;
            }
        }
        let dir = self.locks.join(resource.dir_name());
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

    /// Run `f` against a fresh context and record what it changed; if `f` fails, as when
    /// refused, nothing is recorded.
    ///
    /// The context lives only for this call. `f` is quantified over the context's lifetime, so
    /// nothing it is handed (the context, its own mutable changes and workspaces) can be
    /// returned: `T` cannot name `'txn`. Inside, `txn.change` is committed state and the arrays
    /// are in-flight state; an in-flight object's own methods see its fields and reach other
    /// changes through the context.
    ///
    /// A change is declared whole. What is written of it is what `f` left different: a log
    /// commit of the actions that take the committed change to the in-flight one, and its
    /// branch where the tip moved, or was given to a change that had none.
    pub fn transact_<T, F>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        change_ids: &[&ChangeIdRef],
        workspace_ops: &[WorkspaceOp<'_>],
        f: F,
    ) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Change<'txn>], &mut [Workspace<'txn>]) -> Result<T>,
    {
        // workspaces, then changes, always, so two transactions cannot wait on each other
        let workspace_ids = workspace_ops.iter().map(WorkspaceOp::id).collect::<Result<Vec<_>>>()?;
        let mut locks = self.lock(Resource::Workspace, workspace_ids.iter())?;
        // A fast-forward writes a workspace's files under only the lock of the change it holds,
        // so touching a workspace takes that lock too. What it holds cannot change while its own
        // lock is held.
        let repo = self.repo.to_thread_local();
        let mut held = Vec::new();
        for op in workspace_ops {
            if let Some(change) = op.held(&repo)?
                && !change_ids.iter().any(|id| **id == *change)
            {
                held.push(change);
            }
        }
        locks.extend(self.lock(Resource::Change, change_ids.iter().copied().chain(held.iter().map(|id| &**id)))?);
        // TODO(joel): retry on ref contention instead of surfacing it
        let txn = Transaction::new(repo, &self.actor, locks, allow);

        let mut changes = Vec::new();
        for id in change_ids {
            changes.push(txn.change(id)?.clone());
        }
        let mut workspaces = Vec::new();
        for op in workspace_ops {
            workspaces.push(op.before(&txn)?);
        }

        let out = f(&txn, &mut changes, &mut workspaces)?;

        txn.confirm()?;

        // Every log and branch lands in one ref transaction, so a partial write cannot be observed.
        // TODO(joel): a change only read is not guarded against plain git moving its branch
        // meanwhile; an edit of each declared branch to the tip it already has would be.
        let mut edits = Vec::new();
        let mut moved = Vec::new();
        let mut born = Vec::new();
        for change in &changes {
            let before = txn.change(change.id())?;
            edits.extend(change.write_since(before)?);
            let (expected, message) = match (before.branch(), change.branch()) {
                (None, None) => continue,
                (Some(from), Some(to)) if from == to => continue,
                // A workspace can name a branch before it exists, as a new repository's does
                // until its first sync; the branch's files are then its to hold.
                (None, Some(tip)) => {
                    if let Some(workspace) = change.workspace()? {
                        let workspace = Workspace::load(&txn, workspace.to_ref())?;
                        workspace.check_unoccupied(tip)?;
                        born.push((workspace, tip));
                    }
                    (PreviousValue::MustNotExist, "cabaret: create")
                }
                (Some(from), Some(_)) => {
                    if let Some(workspace) = change.workspace()? {
                        Workspace::load(&txn, workspace.to_ref())?.check_settled()?;
                    }
                    moved.push((change, from));
                    (PreviousValue::MustExistAndMatch(Target::Object(from.0)), "cabaret: update")
                }
                (Some(_), None) => unreachable!("a branch is never taken from a change"),
            };
            edits.push(RefEdit {
                change: RefChange::Update {
                    log: LogChange { mode: RefLog::AndReference, force_create_reflog: false, message: message.into() },
                    expected,
                    new: Target::Object(change.tip()?.0),
                },
                name: change.id().branch_ref(),
                deref: false,
            });
        }
        if !edits.is_empty() {
            txn.repo.edit_references(edits)?;
        }
        // Workspaces are written once the branches have moved: a failed transaction leaves them
        // behind rather than ahead of it.
        for (op, workspace) in workspace_ops.iter().zip(&mut workspaces) {
            match op {
                WorkspaceOp::Insert { .. } => workspace.create(checkout_tip(workspace, &changes)?)?,
                WorkspaceOp::Update { id } => {
                    let before = txn.workspace(*id)?;
                    if before.head != workspace.head {
                        workspace.switch(committed_tip(&txn, &before.head)?, checkout_tip(workspace, &changes)?)?;
                    }
                }
                WorkspaceOp::Delete { .. } => workspace.delete()?,
            }
        }
        for (workspace, tip) in born {
            workspace.populate(tip)?;
        }
        for (change, from) in moved {
            if let Some(workspace) = change.workspace()? {
                Workspace::load(&txn, workspace.to_ref())?.fast_forward(from, change)?;
            }
        }
        Ok(out)
    }

    /// Equivalent to `transact_` but with const sizes
    pub fn transact<const C: usize, const W: usize, T, F>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        change_ids: &[&ChangeIdRef; C],
        workspace_ops: &[WorkspaceOp<'_>; W],
        f: F,
    ) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Change<'txn>; C], &mut [Workspace<'txn>; W]) -> Result<T>,
    {
        self.transact_(allow, change_ids.as_slice(), workspace_ops.as_slice(), |txn, changes, workspaces| {
            f(txn, changes.try_into().expect("one change per id"), workspaces.try_into().expect("one workspace per id"))
        })
    }

    pub fn query<T, F>(&self, f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>) -> Result<T>,
    {
        self.transact(&BTreeSet::new(), &[], &[], |txn, [], []| f(txn))
    }

    // TODO(joel): think about this?
    /// Move `id`'s log by the ref edit `f` makes of it, if any. A transaction of its own: such
    /// an edit joins log commits written elsewhere rather than taking actions now, so no
    /// in-flight change can express it.
    fn edit_log<F>(&self, id: &ChangeIdRef, f: F) -> Result<()>
    where
        F: for<'txn> FnOnce(&'txn Change<'txn>) -> Result<Option<RefEdit>>,
    {
        let allow = BTreeSet::new();
        let txn =
            Transaction::new(self.repo.to_thread_local(), &self.actor, self.lock(Resource::Change, [id])?, &allow);
        if let Some(edit) = f(txn.change(id)?)? {
            txn.repo.edit_reference(edit)?;
        }
        Ok(())
    }

    /// Bring `id`'s log up to date with origin's; see [`Change::merge_origin`].
    pub fn merge_origin_log(&self, id: &ChangeIdRef) -> Result<()> { self.edit_log(id, |change| change.merge_origin()) }

    /// Record in `id`'s log those of `events` it does not yet hold; see [`Change::import`].
    pub fn import_forge_events(&self, id: &ChangeIdRef, events: &[ForgeEvent]) -> Result<()> {
        self.edit_log(id, |change| change.import(events))
    }

    pub fn update_change<T, F>(&self, allow: &BTreeSet<SafeguardKind>, id: &ChangeIdRef, f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut Change<'txn>) -> Result<T>,
    {
        self.transact(allow, &[id], &[], |txn, [change], []| f(txn, change))
    }
}
