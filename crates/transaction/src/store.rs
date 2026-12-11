use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};

use cabaret_types::{
    ChangeId, ChangeIdRef, Result, RevisionId, WorkspaceId, WorkspaceIdRef, log::ForgeEvent, safeguard::SafeguardKind,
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
    branch::Branch,
    metadata::Metadata,
    transaction::Transaction,
    workspace::{Head, Status, Workspace},
};

/// A branch in a transaction's write set. A branch that is only read still goes here: there is
/// no read mode, and declaring it keeps it from moving underneath the transaction.
pub enum BranchOp<'a> {
    // TODO(joel): convert tuple-struct to named?
    Update(&'a ChangeIdRef),
    Insert { id: &'a ChangeIdRef, tip: RevisionId },
}

impl<'a> BranchOp<'a> {
    fn id(&self) -> &'a ChangeIdRef {
        match self {
            BranchOp::Update(id) | BranchOp::Insert { id, .. } => id,
        }
    }

    /// The branch before the transaction: as committed, or at `tip` for an insert. An insert
    /// refuses an id whose branch exists: gix's `MustNotExist` lets a ref be rewritten to the
    /// value it already has, which would pass creating a change twice off as a success.
    fn before<'txn>(&self, txn: &'txn Transaction<'txn>) -> Result<Branch<'txn>> {
        Ok(match self {
            BranchOp::Update(id) => txn.branch(id)?.clone(),
            BranchOp::Insert { id, tip } => {
                if txn.repo.try_find_reference(&id.branch_ref())?.is_some() {
                    Err(format!("{id} already exists"))?;
                }
                Branch::new(txn, (*id).to_owned(), *tip)
            }
        })
    }
}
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
fn checkout_tip(workspace: &Workspace<'_>, branches: &[Branch<'_>]) -> Result<RevisionId> {
    match &workspace.head {
        Head::Detached(revision) => Ok(*revision),
        Head::Change(id) => {
            let branch = branches
                .iter()
                .find(|branch| *branch.id() == **id)
                .ok_or_else(|| format!("{id} must be declared to be checked out"))?;
            if let Some(holder) = branch.workspace()?
                && holder != workspace.id()
            {
                Err(format!("{id} is already checked out in workspace {holder}"))?;
            }
            Ok(branch.tip)
        }
    }
}

/// The revision `head` was at as committed.
fn committed_tip<'txn>(txn: &'txn Transaction<'txn>, head: &Head) -> Result<RevisionId> {
    match head {
        Head::Detached(revision) => Ok(*revision),
        Head::Change(id) => Ok(txn.branch(id)?.tip),
    }
}

/// How long a transaction waits for another's locks before giving up; a lock older than this
/// was most likely left behind by a killed process.
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// The independently lockable resources of a repository; each has its own directory of lock
/// files, named by the change (metadata, branch) or workspace they belong to.
#[derive(Clone, Copy, Debug)]
enum Resource {
    Metadata,
    Branch,
    Workspace,
}

impl Resource {
    fn dir_name(self) -> &'static str {
        match self {
            Resource::Metadata => "metadata",
            Resource::Branch => "branch",
            Resource::Workspace => "workspace",
        }
    }
}

/// A repository together with the directory its transactions lock resources in.
pub struct Store {
    pub repo: ThreadSafeRepository,
    /// Under the common dir, so every workspace of the repository shares the same locks.
    pub locks: PathBuf,
}

impl From<ThreadSafeRepository> for Store {
    fn from(repo: ThreadSafeRepository) -> Self {
        let locks = repo.to_thread_local().common_dir().join("cabaret").join("locks");
        Self { repo, locks }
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

    // TODO(joel): transactions do not (yet) modify changes
    /// Run `f` against a fresh context and record what it changed; if `f` fails, as when
    /// refused, nothing is recorded.
    ///
    /// The context lives only for this call. `f` is quantified over the context's lifetime, so
    /// nothing it is handed (the context, its own mutable metadata and branches) can be returned:
    /// `T` cannot name `'txn`. Inside, `txn.metadata` and `txn.branch` are committed state and
    /// the arrays are in-flight state; an in-flight object's own methods see its fields and reach
    /// other changes through the context.
    pub fn transact_<T, F>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        metadata_ids: &[&ChangeIdRef],
        branch_ops: &[BranchOp<'_>],
        workspace_ops: &[WorkspaceOp<'_>],
        f: F,
    ) -> Result<T>
    where
        F: for<'txn> FnOnce(
            &'txn Transaction<'txn>,
            &mut [Metadata<'txn>],
            &mut [Branch<'txn>],
            &mut [Workspace<'txn>],
        ) -> Result<T>,
    {
        // metadata, then workspaces, then branches, always, so two transactions cannot wait on
        // each other
        let mut locks = self.lock(Resource::Metadata, metadata_ids.iter().copied())?;
        let workspace_ids = workspace_ops.iter().map(WorkspaceOp::id).collect::<Result<Vec<_>>>()?;
        locks.extend(self.lock(Resource::Workspace, workspace_ids.iter())?);
        // A fast-forward writes a workspace's files under only the lock of the branch it holds,
        // so touching a workspace takes that lock too. What it holds cannot change while its own
        // lock is held.
        let repo = self.repo.to_thread_local();
        let mut held = Vec::new();
        for op in workspace_ops {
            if let Some(change) = op.held(&repo)?
                && !branch_ops.iter().any(|op| *op.id() == *change)
            {
                held.push(change);
            }
        }
        let branch_ids = branch_ops.iter().map(BranchOp::id).chain(held.iter().map(|change| &**change));
        locks.extend(self.lock(Resource::Branch, branch_ids)?);
        // TODO(joel): retry on ref contention instead of surfacing it
        let txn = Transaction::new(repo, locks, allow);

        // TODO(joel): reconsider this?
        // Metadata needs no insert: a change without a log has empty metadata, and its first
        // append creates the log.
        let mut metadata = Vec::new();
        for id in metadata_ids {
            metadata.push(txn.metadata(id)?.clone());
        }
        let mut branches = Vec::new();
        for op in branch_ops {
            branches.push(op.before(&txn)?);
        }
        let mut workspaces = Vec::new();
        for op in workspace_ops {
            workspaces.push(op.before(&txn)?);
        }

        let out = f(&txn, &mut metadata, &mut branches, &mut workspaces)?;

        txn.confirm()?;

        // TODO(joel): all of this post-processing winds up feeling a little awkward, I wonder if we could generalize or
        // simplify it a bit? E.g., just spitballing, maybe every ordinary operation is really just a ref move that can
        // be built up, sometimes with some arbitrary extra work done after non-atomically (e.g. workspace deletion,
        // etc). Maybe it'd even be cleaner if operations directly described the log entries they wanted to insert into
        // the metadata rather than creating these mutable representations and then checking what mutated within them?

        // Every metadata and branch lands in one ref transaction, so a partial write cannot be observed.
        let mut edits = Vec::new();
        for (id, metadata) in metadata_ids.iter().zip(&metadata) {
            edits.extend(metadata.write_since(txn.metadata(id)?)?);
        }
        let mut moved = Vec::new();
        for (op, branch) in branch_ops.iter().zip(&branches) {
            let before = op.before(&txn)?;
            let (expected, message) = match op {
                BranchOp::Insert { .. } => (PreviousValue::MustNotExist, "cabaret: create"),
                BranchOp::Update(_) if branch.tip != before.tip => {
                    moved.push((branch, before.tip));
                    (PreviousValue::MustExistAndMatch(Target::Object(before.tip.0)), "cabaret: update")
                }
                BranchOp::Update(_) => continue,
            };
            edits.push(RefEdit {
                change: RefChange::Update {
                    log: LogChange { mode: RefLog::AndReference, force_create_reflog: false, message: message.into() },
                    expected,
                    new: Target::Object(branch.tip.0),
                },
                name: branch.id().branch_ref(),
                deref: false,
            });
        }
        // A workspace whose branch moves follows it, so must hold nothing of its own: what a caller
        // allowed past is dropped. A declared workspace is the transaction's own to write, as a
        // commit's already holds its branch's new tip.
        let mut following = Vec::new();
        for (branch, from) in &moved {
            if let Some(id) = branch.workspace()?
                && !workspace_ids.contains(&id)
            {
                let mut workspace = Workspace::load(&txn, id.to_ref())?;
                workspace.check_settled()?;
                if txn.allows(&SafeguardKind::Uncommitted) {
                    workspace.discard_tracked()?;
                }
                if workspace.status()? == Status::Modified {
                    Err(format!("workspace {id} has local changes"))?;
                }
                following.push((workspace, *from, branch.tip));
            }
        }
        // A workspace can name a branch before it exists, as a new repository's does until its
        // first sync; the branch's files are then its to hold.
        let mut born = Vec::new();
        for (op, branch) in branch_ops.iter().zip(&branches) {
            if let BranchOp::Insert { .. } = op
                && let Some(workspace) = branch.workspace()?
            {
                let workspace = Workspace::load(&txn, workspace.to_ref())?;
                workspace.check_unoccupied(branch.tip)?;
                born.push((workspace, branch.tip));
            }
        }
        if !edits.is_empty() {
            txn.repo.edit_references(edits)?;
        }
        // Workspaces are written once the branches have moved: a failed transaction leaves them
        // behind rather than ahead of it.
        for (op, workspace) in workspace_ops.iter().zip(&mut workspaces) {
            match op {
                WorkspaceOp::Insert { .. } => workspace.create(checkout_tip(workspace, &branches)?)?,
                WorkspaceOp::Update { id } => {
                    let before = txn.workspace(*id)?;
                    if before.head != workspace.head {
                        workspace.switch(committed_tip(&txn, &before.head)?, checkout_tip(workspace, &branches)?)?;
                    }
                }
                WorkspaceOp::Delete { .. } => workspace.delete()?,
            }
        }
        for (workspace, tip) in born {
            workspace.populate(tip)?;
        }
        for (mut workspace, from, to) in following {
            workspace.fast_forward(from, to)?;
        }
        Ok(out)
    }

    /// Equivalent to `transact_` but with const sizes
    pub fn transact<const L: usize, const M: usize, const N: usize, T, F>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        metadata_ids: &[&ChangeIdRef; L],
        branch_ops: &[BranchOp<'_>; M],
        workspace_ops: &[WorkspaceOp<'_>; N],
        f: F,
    ) -> Result<T>
    where
        F: for<'txn> FnOnce(
            &'txn Transaction<'txn>,
            &mut [Metadata<'txn>; L],
            &mut [Branch<'txn>; M],
            &mut [Workspace<'txn>; N],
        ) -> Result<T>,
    {
        self.transact_(
            allow,
            metadata_ids.as_slice(),
            branch_ops.as_slice(),
            workspace_ops.as_slice(),
            |txn, metadata, branches, workspaces| {
                f(
                    txn,
                    metadata.try_into().expect("one metadata per id"),
                    branches.try_into().expect("one branch per id"),
                    workspaces.try_into().expect("one workspace per id"),
                )
            },
        )
    }

    pub fn query<T, F>(&self, f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>) -> Result<T>,
    {
        self.transact(&BTreeSet::new(), &[], &[], &[], |txn, [], [], []| f(txn))
    }

    // TODO(joel): think about this?
    /// Move `id`'s log by the ref edit `f` makes of its metadata, if any. A transaction of its
    /// own: such an edit joins log commits written elsewhere rather than taking actions now, so
    /// no in-flight metadata can express it.
    fn edit_log<F>(&self, id: &ChangeIdRef, f: F) -> Result<()>
    where
        F: for<'txn> FnOnce(&'txn Metadata<'txn>) -> Result<Option<RefEdit>>,
    {
        let allow = BTreeSet::new();
        let txn = Transaction::new(self.repo.to_thread_local(), self.lock(Resource::Metadata, [id])?, &allow);
        if let Some(edit) = f(txn.metadata(id)?)? {
            txn.repo.edit_reference(edit)?;
        }
        Ok(())
    }

    /// Bring `id`'s log up to date with origin's; see [`Metadata::merge_origin`].
    pub fn merge_origin_log(&self, id: &ChangeIdRef) -> Result<()> {
        self.edit_log(id, |metadata| metadata.merge_origin())
    }

    /// Record in `id`'s log those of `events` it does not yet hold; see [`Metadata::import`].
    pub fn import_forge_events(&self, id: &ChangeIdRef, events: &[ForgeEvent]) -> Result<()> {
        self.edit_log(id, |metadata| metadata.import(events))
    }

    pub fn update_metadata<T, F>(&self, allow: &BTreeSet<SafeguardKind>, id: &ChangeIdRef, f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut Metadata<'txn>) -> Result<T>,
    {
        self.transact(allow, &[id], &[], &[], |txn, [metadata], [], []| f(txn, metadata))
    }
}
