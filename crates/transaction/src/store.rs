use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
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

<<<<<<< record-actions
use crate::{
    change::{Change, Log},
    transaction::Transaction,
    workspace::{Head, Workspace},
};
||||||| base
use crate::{
    branch::Branch,
    metadata::Metadata,
    transaction::Transaction,
    workspace::{Head, Workspace},
};
=======
use crate::{branch::Branch, metadata::Metadata, transaction::Transaction, workspace::Workspace};
>>>>>>> origin/record-actions

<<<<<<< record-actions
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

/// The revision a workspace holding `change` has checked out: that of its local branch, which
/// the tip of a change archived elsewhere need not be.
fn held_at(change: &Change<'_>) -> RevisionId { change.local().unwrap_or(change.tip()) }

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
            Ok(held_at(change))
        }
    }
}

/// The revision `head` was at as committed.
fn committed_tip<'txn>(txn: &'txn Transaction<'txn>, head: &Head) -> Result<RevisionId> {
    match head {
        Head::Detached(revision) => Ok(*revision),
        Head::Change(id) => Ok(held_at(txn.change(id)?)),
    }
}

||||||| base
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

=======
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
>>>>>>> origin/record-actions
/// How long a transaction waits for another's locks before giving up; a lock older than this
/// was most likely left behind by a killed process.
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// The independently lockable resources of a repository; each has its own directory of lock
<<<<<<< record-actions
/// files, named by the change or workspace they belong to. A change's lock covers both its log
/// and its branch.
||||||| base
/// files, named by the change (metadata, branch) or workspace they belong to.
=======
/// files, named by the change they belong to.
>>>>>>> origin/record-actions
#[derive(Clone, Copy, Debug)]
enum Resource {
<<<<<<< record-actions
    Change,
    Workspace,
||||||| base
    Metadata,
    Branch,
    Workspace,
=======
    Metadata,
    Branch,
>>>>>>> origin/record-actions
}

impl Resource {
    fn dir_name(self) -> &'static str {
        match self {
<<<<<<< record-actions
            Resource::Change => "change",
            Resource::Workspace => "workspace",
||||||| base
            Resource::Metadata => "metadata",
            Resource::Branch => "branch",
            Resource::Workspace => "workspace",
=======
            Resource::Metadata => "metadata",
            Resource::Branch => "branch",
>>>>>>> origin/record-actions
        }
    }
}

/// `ids` as a set; a transaction holds one in-flight copy of each `kind` it declares.
fn distinct<Id: Ord>(kind: &str, ids: impl IntoIterator<Item = Id>) -> Result<BTreeSet<Id>> {
    let mut unique = BTreeSet::new();
    for id in ids {
        if !unique.insert(id) {
            Err(format!("cannot declare the same {kind} twice"))?;
        }
    }
    Ok(unique)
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
    fn lock<Id: Ord + fmt::Display>(&self, resource: Resource, ids: BTreeSet<Id>) -> Result<Vec<Marker>> {
        let dir = self.locks.join(resource.dir_name());
        let mut locks = Vec::with_capacity(ids.len());
        for id in ids {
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
<<<<<<< record-actions
    /// nothing it is handed (the context, its own mutable changes and workspaces) can be
    /// returned: `T` cannot name `'txn`. Inside, `txn.change` is committed state and the arrays
    /// are in-flight state; an in-flight object's own methods see its fields and reach other
    /// changes through the context.
    ///
    /// A change that is only read is still declared: there is no read mode, and declaring it
    /// keeps its branch from moving underneath the transaction.
    ///
    /// `f` also returns the change named `creating`, when one is, built with [`Change::create`]:
    /// what does not exist cannot be declared.
    // TODO-someday(joel): why don't we need a `ChangeOp` or similar here?
    //
    // claude: All `BranchOp` said beyond the id was "insert at this tip", which the closure now says itself with
    // `Change::create`; whether to create, move or leave the branch is read off how the change differs afterwards. A
    // workspace still needs its op, as an insert takes a path and a delete leaves nothing to compare. The cost is
    // that declaring a change that is to be created looks like declaring any other. `definite-tip` gives creating
    // its own entry on the store, since by then a change that does not exist cannot be loaded to be declared.
    //
    // joel: will revisit in definit-tip
    //
    // claude: `Store::create` is that entry, as of `create-path`: a change to be created is no longer declared
    // among the rest.
    fn transact_<T, F>(
||||||| base
    /// nothing it is handed (the context, its own mutable metadata and branches) can be returned:
    /// `T` cannot name `'txn`. Inside, `txn.metadata` and `txn.branch` are committed state and
    /// the arrays are in-flight state; an in-flight object's own methods see its fields and reach
    /// other changes through the context.
    pub fn transact_<T, F>(
=======
    /// nothing it is handed (the context, its own mutable metadata and branches) can be returned:
    /// `T` cannot name `'txn`. Inside, `txn.metadata` and `txn.branch` are committed state and
    /// the arrays are in-flight state; an in-flight object's own methods see its fields and reach
    /// other changes through the context.
    ///
    /// Workspaces have no locks of their own: a workspace's files and HEAD are guarded by the
    /// lock of the branch it holds, so `f` declares that branch, checks the workspace still holds
    /// it, and writes with [`Transaction::defer`].
    pub fn transact_<T, F>(
>>>>>>> origin/record-actions
        &self,
        allow: &BTreeSet<SafeguardKind>,
<<<<<<< record-actions
        change_ids: &[&ChangeIdRef],
        creating: Option<&ChangeIdRef>,
        workspace_ops: &[WorkspaceOp<'_>],
||||||| base
        metadata_ids: &[&ChangeIdRef],
        branch_ops: &[BranchOp<'_>],
        workspace_ops: &[WorkspaceOp<'_>],
=======
        metadata_ids: &[&ChangeIdRef],
        branch_ops: &[BranchOp<'_>],
>>>>>>> origin/record-actions
        f: F,
    ) -> Result<T>
    where
<<<<<<< record-actions
        F: for<'txn> FnOnce(
            &'txn Transaction<'txn>,
            &mut [Change<'txn>],
            &mut [Workspace<'txn>],
        ) -> Result<(T, Option<Change<'txn>>)>,
||||||| base
        F: for<'txn> FnOnce(
            &'txn Transaction<'txn>,
            &mut [Metadata<'txn>],
            &mut [Branch<'txn>],
            &mut [Workspace<'txn>],
        ) -> Result<T>,
=======
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Metadata<'txn>], &mut [Branch<'txn>]) -> Result<T>,
>>>>>>> origin/record-actions
    {
<<<<<<< record-actions
        // workspaces, then changes, always, so two transactions cannot wait on each other
        let workspace_ids = workspace_ops.iter().map(WorkspaceOp::id).collect::<Result<Vec<_>>>()?;
        let mut locks = self.lock(Resource::Workspace, distinct("workspace", workspace_ids.iter())?)?;
        // A fast-forward writes a workspace's files under only the lock of the change it holds,
        // so touching a workspace takes that lock too. What it holds cannot change while its own
        // lock is held.
||||||| base
        // metadata, then workspaces, then branches, always, so two transactions cannot wait on
        // each other
        let mut locks = self.lock(Resource::Metadata, metadata_ids.iter().copied())?;
        let workspace_ids = workspace_ops.iter().map(WorkspaceOp::id).collect::<Result<Vec<_>>>()?;
        locks.extend(self.lock(Resource::Workspace, workspace_ids.iter())?);
        // A fast-forward writes a workspace's files under only the lock of the branch it holds,
        // so touching a workspace takes that lock too. What it holds cannot change while its own
        // lock is held.
=======
        // metadata, then branches, always, so two transactions cannot wait on each other
        let mut locks = self.lock(Resource::Metadata, metadata_ids.iter().copied())?;
        locks.extend(self.lock(Resource::Branch, branch_ops.iter().map(BranchOp::id))?);
>>>>>>> origin/record-actions
        let repo = self.repo.to_thread_local();
<<<<<<< record-actions
        let held = workspace_ops.iter().map(|op| op.held(&repo)).collect::<Result<Vec<_>>>()?;
        let mut locked = distinct("change", change_ids.iter().copied().chain(creating))?;
        locked.extend(held.iter().flatten().map(|change| &**change));
        locks.extend(self.lock(Resource::Change, locked)?);
||||||| base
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
=======
>>>>>>> origin/record-actions
        // TODO(joel): retry on ref contention instead of surfacing it
        let txn = Transaction::new(repo, &self.actor, locks, allow);

        // A log left with no branch keeps its name: a change created under it would take its
        // review for commits it was never of.
        if let Some(id) = creating {
            for name in [id.branch_ref(), id.origin_branch_ref(), id.log_ref()] {
                if txn.repo.try_find_reference(&name)?.is_some() {
                    Err(format!("{id} already exists"))?;
                }
            }
        }

        // A change without a log has nothing logged, and its first append creates the log; one
        // without a local branch is given it by the first move of its tip, or by being checked out.
        let mut changes = Vec::new();
        for id in change_ids {
            changes.push(txn.change(id)?.clone());
        }

<<<<<<< record-actions
        let (out, created_change) = f(&txn, &mut changes, &mut workspaces)?;

        // A workspace's head names a local branch.
        for (op, workspace) in workspace_ops.iter().zip(&workspaces) {
            let held = |change: &&mut Change<'_>| workspace.change().is_some_and(|id| **id == *change.id());
            if !matches!(op, WorkspaceOp::Delete { .. })
                && let Some(change) = changes.iter_mut().find(held)
            {
                change.keep_local();
            }
        }
||||||| base
        let out = f(&txn, &mut metadata, &mut branches, &mut workspaces)?;
=======
        let out = f(&txn, &mut metadata, &mut branches)?;
>>>>>>> origin/record-actions

        txn.confirm()?;

        // TODO(joel): this post-processing winds up feeling a little awkward. Maybe it'd be cleaner if operations
        // directly described the log entries they wanted to insert into the metadata rather than creating these
        // mutable representations and then checking what mutated within them?

        // Every log and branch lands in one ref transaction, so a partial write cannot be observed.
        let mut written = Vec::new();
        for change in &changes {
            written.push((txn.change(change.id())?, change));
        }
        // A created change is written against nothing logged and no branch.
        let blank;
        if let Some(change) = &created_change {
            assert_eq!(Some(change.id()), creating, "only the change declared as created is");
            blank = Change::new(&txn, change.id().to_owned(), None, change.tip(), None);
            written.push((&blank, change));
        }
        let mut edits = Vec::new();
        for &(before, change) in &written {
            // It is read at what its archive recorded, so a branch moved would go unseen.
            if before.archived && change.archived && before.tip != change.tip {
                Err(format!("{} is archived, so stays where its archive left it", change.id()))?;
            }
            edits.extend(change.write_since(before)?);
        }
        let mut created = Vec::new();
        let mut moved = Vec::new();
        for (before, change) in written {
            let (tip, expected, message) = match (before.local(), change.local()) {
                // The first write here to a change, new or read at origin's until now.
                (None, Some(tip)) => {
                    // Read afresh: `MustNotExist` passes a branch made meanwhile at this very tip.
                    if txn.repo.try_find_reference(&change.id().branch_ref())?.is_some() {
                        Err(format!("{} already exists", change.id()))?;
                    }
                    created.push((change, tip));
                    (tip, PreviousValue::MustNotExist, "cabaret: create")
                }
                (Some(before), Some(tip)) if tip != before => {
                    moved.push((change, before));
                    (tip, PreviousValue::MustExistAndMatch(Target::Object(before.0)), "cabaret: update")
                }
                (Some(_), Some(_)) | (None, None) => continue,
                (Some(_), None) => unreachable!("a local branch is never taken from a change"),
            };
            edits.push(RefEdit {
                change: RefChange::Update {
                    log: LogChange { mode: RefLog::AndReference, force_create_reflog: false, message: message.into() },
                    expected,
                    new: Target::Object(tip.0),
                },
                name: change.id().branch_ref(),
                deref: false,
            });
        }
        for (change, _) in &moved {
            if let Some(workspace) = change.workspace()? {
                Workspace::load(&txn, workspace.to_ref())?.check_settled()?;
            }
        }
        // A workspace can name a branch before it exists, as a new repository's does until its
        // first sync; the branch's files are then its to hold.
        let mut born = Vec::new();
        for (change, tip) in created {
            if let Some(workspace) = change.workspace()? {
                let workspace = Workspace::load(&txn, workspace.to_ref())?;
                workspace.check_unoccupied(tip)?;
                born.push((workspace, tip));
            }
        }
        let committed = !edits.is_empty();
        if committed {
            txn.repo.edit_references(edits)?;
        }
<<<<<<< record-actions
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
||||||| base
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
=======
        // Nothing below can be undone or refused: the refs are written. Workspaces follow them
        // here, so that a failed transaction leaves them behind rather than ahead of it.
        let follow_up = || -> Result<()> {
            txn.run_deferred()?;
            for (workspace, tip) in born {
                workspace.populate(tip)?;
>>>>>>> origin/record-actions
            }
<<<<<<< record-actions
        }
        for (workspace, tip) in born {
            workspace.populate(tip)?;
        }
        for (change, from) in moved {
            if let Some(workspace) = change.workspace()? {
                Workspace::load(&txn, workspace.to_ref())?.fast_forward(from, change)?;
||||||| base
        }
        for (workspace, tip) in born {
            workspace.populate(tip)?;
        }
        for (branch, from) in moved {
            if let Some(workspace) = branch.workspace()? {
                Workspace::load(&txn, workspace.to_ref())?.fast_forward(from, branch)?;
=======
            for (branch, from) in moved {
                if let Some(workspace) = branch.workspace()? {
                    Workspace::load(&txn, workspace.to_ref())?.fast_forward(from, branch)?;
                }
>>>>>>> origin/record-actions
            }
            Ok(())
        };
        match follow_up() {
            Err(error) if committed => Err(format!("recorded, but what follows it failed: {error:?}"))?,
            followed => followed?,
        }
        Ok(out)
    }

    /// Create the change `id` as `f` returns it, built with [`Change::create`]; `f` may write to
    /// `change_ids` besides. A name that already has a branch, here or on origin, or a log is
    /// refused.
    pub fn create<const M: usize, F>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        id: &ChangeIdRef,
        change_ids: &[&ChangeIdRef; M],
        f: F,
    ) -> Result<()>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Change<'txn>; M]) -> Result<Change<'txn>>,
    {
        self.transact_(allow, change_ids.as_slice(), Some(id), &[], |txn, changes, _| {
            Ok(((), Some(f(txn, changes.try_into().expect("one change per id"))?)))
        })
    }

    /// Equivalent to `transact_` but with const sizes
<<<<<<< record-actions
    pub fn transact<const M: usize, const N: usize, T, F>(
||||||| base
    pub fn transact<const L: usize, const M: usize, const N: usize, T, F>(
=======
    pub fn transact<const L: usize, const M: usize, T, F>(
>>>>>>> origin/record-actions
        &self,
        allow: &BTreeSet<SafeguardKind>,
<<<<<<< record-actions
        change_ids: &[&ChangeIdRef; M],
        workspace_ops: &[WorkspaceOp<'_>; N],
||||||| base
        metadata_ids: &[&ChangeIdRef; L],
        branch_ops: &[BranchOp<'_>; M],
        workspace_ops: &[WorkspaceOp<'_>; N],
=======
        metadata_ids: &[&ChangeIdRef; L],
        branch_ops: &[BranchOp<'_>; M],
>>>>>>> origin/record-actions
        f: F,
    ) -> Result<T>
    where
<<<<<<< record-actions
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Change<'txn>; M], &mut [Workspace<'txn>; N]) -> Result<T>,
||||||| base
        F: for<'txn> FnOnce(
            &'txn Transaction<'txn>,
            &mut [Metadata<'txn>; L],
            &mut [Branch<'txn>; M],
            &mut [Workspace<'txn>; N],
        ) -> Result<T>,
=======
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut [Metadata<'txn>; L], &mut [Branch<'txn>; M]) -> Result<T>,
>>>>>>> origin/record-actions
    {
<<<<<<< record-actions
        self.transact_(allow, change_ids.as_slice(), None, workspace_ops.as_slice(), |txn, changes, workspaces| {
            let out = f(
                txn,
                changes.try_into().expect("one change per id"),
                workspaces.try_into().expect("one workspace per id"),
            )?;
            Ok((out, None))
        })
||||||| base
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
=======
        self.transact_(allow, metadata_ids.as_slice(), branch_ops.as_slice(), |txn, metadata, branches| {
            f(txn, metadata.try_into().expect("one metadata per id"), branches.try_into().expect("one branch per id"))
        })
>>>>>>> origin/record-actions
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
    /// in-flight change can express it. It asks for no change, which `id` may name only once
    /// the commits are joined.
    fn edit_log<F>(&self, id: &ChangeIdRef, f: F) -> Result<()>
    where
        F: for<'txn> FnOnce(&Log<'txn>) -> Result<Option<RefEdit>>,
    {
        let allow = BTreeSet::new();
        let txn = Transaction::new(
            self.repo.to_thread_local(),
            &self.actor,
            self.lock(Resource::Change, BTreeSet::from([id]))?,
            &allow,
        );
        if let Some(edit) = f(&Log::load(&txn, id)?)? {
            txn.repo.edit_reference(edit)?;
        }
        Ok(())
    }

    /// Bring `id`'s log up to date with origin's.
    pub fn merge_origin_log(&self, id: &ChangeIdRef) -> Result<()> { self.edit_log(id, |log| log.merge_origin()) }

    /// Record in `id`'s log those of `events` it does not yet hold.
    pub fn import_forge_events(&self, id: &ChangeIdRef, events: &[ForgeEvent]) -> Result<()> {
        self.edit_log(id, |log| log.import(events))
    }

    pub fn update_change<T, F>(&self, allow: &BTreeSet<SafeguardKind>, id: &ChangeIdRef, f: F) -> Result<T>
    where
        F: for<'txn> FnOnce(&'txn Transaction<'txn>, &mut Change<'txn>) -> Result<T>,
    {
<<<<<<< record-actions
        self.transact(allow, &[id], &[], |txn, [change], []| f(txn, change))
||||||| base
        self.transact(allow, &[id], &[], &[], |txn, [metadata], [], []| f(txn, metadata))
=======
        self.transact(allow, &[id], &[], |txn, [metadata], []| f(txn, metadata))
>>>>>>> origin/record-actions
    }
}
