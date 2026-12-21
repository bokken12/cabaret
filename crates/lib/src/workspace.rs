use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

<<<<<<< record-actions
use cabaret_transaction::{Head, Status, WorkspaceOp};
||||||| base
use cabaret_transaction::{BranchOp, Head, Status, WorkspaceOp};
=======
use cabaret_transaction::{BranchOp, Status, Transaction, Workspace};
>>>>>>> origin/record-actions
use cabaret_types::{
    ChangeId, ChangeIdRef, Result, WorkspaceId, WorkspaceIdRef,
    safeguard::{Safeguard, SafeguardKind},
};
use gix::bstr::ByteSlice;

use crate::cabaret::Cabaret;

/// What [`Cabaret::workspace_prune`] did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Prune {
    pub removed: BTreeSet<WorkspaceId>,
    /// Workspaces of archived changes left standing, each with why it could not go.
    pub kept: BTreeMap<WorkspaceId, String>,
}

impl Cabaret {
    // Workspace operations

    /// Every workspace and the change checked out in it, `None` where HEAD is detached.
    pub fn workspaces(&self) -> Result<BTreeMap<WorkspaceId, Option<ChangeId>>> {
        self.store.query(|txn| {
            let mut workspaces = BTreeMap::new();
            for workspace in txn.workspaces()? {
                let change = txn.workspace(workspace.to_ref())?.change().cloned();
                workspaces.insert(workspace, change);
            }
            Ok(workspaces)
        })
    }

    /// Run `f` on `workspace_id`'s workspace under the lock of the branch it holds, which guards
    /// its files and HEAD, and that of `also`. Which lock to take is only known by reading what
    /// the workspace holds, so it may have switched by the time the lock is held.
    // TODO-someday(joel): a workspace with a detached HEAD holds no branch, so nothing guards it
    fn transact_workspace<T>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        workspace_id: WorkspaceIdRef<'_>,
        also: Option<&ChangeIdRef>,
        f: impl for<'txn> FnOnce(&'txn Transaction<'txn>, &'txn Workspace<'txn>) -> Result<T>,
    ) -> Result<T> {
        let held = self.store.query(|txn| Ok(txn.workspace(workspace_id)?.change().cloned()))?;
        let branches: BTreeSet<&ChangeIdRef> = held.as_deref().into_iter().chain(also).collect();
        let branches: Vec<_> = branches.into_iter().map(BranchOp::Update).collect();
        self.store.transact_(allow, &[], &branches, |txn, _, _| {
            let workspace = txn.workspace(workspace_id)?;
            if workspace.change() != held.as_ref() {
                Err(format!("workspace {workspace_id} was switched meanwhile; try again"))?;
            }
            f(txn, workspace)
        })
    }

    pub fn workspace_holding(&self, change_id: &ChangeIdRef) -> Result<Option<WorkspaceId>> {
        self.store.query(|txn| txn.change(change_id)?.workspace())
    }

    /// The workspace holding `change_id`, which the operations on a change's files need.
    pub fn workspace_of(&self, change_id: &ChangeIdRef) -> Result<WorkspaceId> {
        self.workspace_holding(change_id)?
            .ok_or_else(|| format!("{change_id} is not checked out in any workspace").into())
    }

    /// The workspace whose working directory is `path`.
    pub fn workspace_at(&self, path: &Path) -> Result<WorkspaceId> {
        let path = fs::canonicalize(path)?;
        self.store.query(|txn| {
            for workspace in txn.workspaces()? {
                if fs::canonicalize(txn.workspace(workspace.to_ref())?.path()).ok().as_deref() == Some(&path) {
                    return Ok(workspace);
                }
            }
            Err(format!("no workspace at {}", path.display()).into())
        })
    }

    /// The git directory every workspace of the repository shares, where changes are recorded.
    pub fn common_dir(&self) -> PathBuf { self.store.repo.to_thread_local().common_dir().to_owned() }

    /// The workspace this instance was opened in, `None` when opened outside any.
    pub fn workspace_current(&self) -> Result<Option<WorkspaceId>> { self.store.query(|txn| txn.current_workspace()) }

    pub fn workspace_path(&self, workspace_id: WorkspaceIdRef<'_>) -> Result<PathBuf> {
        self.store.query(|txn| Ok(txn.workspace(workspace_id)?.path().to_owned()))
    }

    /// Create a workspace holding `change_id` at `path`, or the default location, and return
    /// where it was made. Declaring the change keeps its branch still while the files are written.
    pub fn workspace_add(&self, change_id: &ChangeIdRef, path: Option<PathBuf>) -> Result<PathBuf> {
        let path = match path {
            Some(path) => std::path::absolute(path)?,
            None => self.default_workspace_path(change_id)?,
        };
<<<<<<< record-actions
        self.store.transact(
            &BTreeSet::new(),
            &[change_id],
            &[WorkspaceOp::Insert { path: &path, head: Head::Change(change_id.to_owned()) }],
            |_txn, [_change], [_workspace]| Ok(()),
        )?;
||||||| base
        self.store.transact(
            &BTreeSet::new(),
            &[],
            &[BranchOp::Update(change_id)],
            &[WorkspaceOp::Insert { path: &path, head: Head::Change(change_id.to_owned()) }],
            |_txn, [], [_branch], [_workspace]| Ok(()),
        )?;
=======
        self.store.transact(&BTreeSet::new(), &[], &[BranchOp::Update(change_id)], |txn, [], [_branch]| {
            let (path, change_id) = (path.clone(), change_id.to_owned());
            txn.defer(move |txn| Workspace::create(txn, &path, txn.branch(&change_id)?));
            Ok(())
        })?;
>>>>>>> origin/record-actions
        Ok(path)
    }

    /// Beside the main workspace as `<name>-<change>`, so checkouts of several repositories can
    /// share a parent directory. A bare repository has no main workspace; its workspaces go
    /// beside its git dir as `<change>`, in the project directory a `.git` file marks as its own.
    fn default_workspace_path(&self, change_id: &ChangeIdRef) -> Result<PathBuf> {
        let main = self.store.repo.to_thread_local().main_repo()?;
        // `~` for the slashes a directory name cannot hold; git forbids it in branch names, so no
        // two changes share a directory
        let change = gix::path::from_bstring(change_id.as_bstr().replace("/", "~"))?;
        let Some(workdir) = main.workdir() else {
            // Canonical, as a linked workspace reaches its common dir through `..` segments.
            let git_dir = fs::canonicalize(main.git_dir())?;
            let project = git_dir.parent().ok_or("bare repository has no parent directory")?;
            let marked = gix::open(project).ok().and_then(|repo| fs::canonicalize(repo.git_dir()).ok());
            if marked.as_deref() != Some(&*git_dir) {
                Err(format!(
                    "no .git file marks {} as the bare repository's own directory; pass a path, or lay the \
                     repository out as <dir>/.bare with a .git file pointing at it",
                    project.display()
                ))?;
            }
            return Ok(project.join(change));
        };
        let mut name = workdir.file_name().ok_or("main workspace has no directory name")?.to_os_string();
        name.push("-");
        name.push(change.as_os_str());
        Ok(workdir.parent().ok_or("main workspace has no parent directory")?.join(name))
    }

    /// Remove `workspace_id`; allowing uncommitted changes deletes them with it.
    pub fn workspace_remove(&self, workspace_id: WorkspaceIdRef<'_>, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
<<<<<<< record-actions
        let delete = [WorkspaceOp::Delete { id: workspace_id }];

        self.store.transact(allow, &[], &delete, |txn, [], [workspace]| {
            if workspace_id == WorkspaceIdRef::Main {
                Err("the main workspace cannot be removed")?;
            }

||||||| base
        let delete = [WorkspaceOp::Delete { id: workspace_id }];

        self.store.transact(allow, &[], &[], &delete, |txn, [], [], [workspace]| {
            if workspace_id == WorkspaceIdRef::Main {
                Err("the main workspace cannot be removed")?;
            }

=======
        if workspace_id == WorkspaceIdRef::Main {
            Err("the main workspace cannot be removed")?;
        }
        self.transact_workspace(allow, workspace_id, None, |txn, workspace| {
            let workspace_id = workspace_id.into_owned();
>>>>>>> origin/record-actions
            match workspace.status()? {
                Status::Clean => (),
                Status::Untracked | Status::Modified => {
                    txn.check(Safeguard::Uncommitted { workspace: workspace_id.clone() });
                }
            }
            let drop_local_changes = txn.allows(&SafeguardKind::Uncommitted);
            txn.defer(move |txn| txn.workspace(workspace_id.to_ref())?.delete(drop_local_changes));
            Ok(())
        })
    }

    pub fn workspace_prune(&self) -> Result<Prune> {
        let archived = self.store.query(|txn| {
            let mut archived = BTreeMap::new();
            for workspace in txn.workspaces()? {
                if let Some(change) = txn.workspace(workspace.to_ref())?.change()
                    && txn.find(change)?.is_some_and(|held| held.archived)
                {
                    archived.insert(workspace, change.clone());
                }
            }
            Ok(archived)
        })?;
        let mut prune = Prune::default();
        for (workspace, change) in archived {
<<<<<<< record-actions
            let removed = self.store.transact(
                &BTreeSet::new(),
                &[&change],
                &[WorkspaceOp::Delete { id: workspace.to_ref() }],
                |_txn, [held], [workspace]| {
                    // The workspace was found before its lock was taken, so it may have switched since.
                    if workspace.change() != Some(&change) {
                        Err(format!("{change} is no longer checked out in workspace {}", workspace.id()))?;
                    }
                    if !held.archived {
                        Err(format!("{change} is no longer archived"))?;
                    }
                    Ok(())
                },
            );
||||||| base
            let removed = self.store.transact(
                &BTreeSet::new(),
                &[&change],
                &[],
                &[WorkspaceOp::Delete { id: workspace.to_ref() }],
                |_txn, [metadata], [], [workspace]| {
                    // The workspace was found before its lock was taken, so it may have switched since.
                    if workspace.change() != Some(&change) {
                        Err(format!("{change} is no longer checked out in workspace {}", workspace.id()))?;
                    }
                    if !metadata.archived {
                        Err(format!("{change} is no longer archived"))?;
                    }
                    Ok(())
                },
            );
=======
            let branches = [BranchOp::Update(&change)];
            let removed = self.store.transact(&BTreeSet::new(), &[&change], &branches, |txn, [metadata], [branch]| {
                if branch.workspace()?.as_ref() != Some(&workspace) {
                    Err(format!("{change} is no longer checked out here"))?;
                }
                if !metadata.archived {
                    Err(format!("{change} is no longer archived"))?;
                }
                let workspace = workspace.clone();
                txn.defer(move |txn| txn.workspace(workspace.to_ref())?.delete(false));
                Ok(())
            });
>>>>>>> origin/record-actions
            match removed {
                Ok(()) => {
                    prune.removed.insert(workspace);
                }
                Err(error) => {
                    prune.kept.insert(workspace, format!("{error:?}"));
                }
            }
        }
        Ok(prune)
    }

    /// Check out `change_id` in `workspace_id`; allowing uncommitted changes drops those to
    /// tracked files, leaving untracked ones be.
    pub fn workspace_switch(
        &self,
        workspace_id: WorkspaceIdRef<'_>,
        change_id: &ChangeIdRef,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
<<<<<<< record-actions
        let update = [WorkspaceOp::Update { id: workspace_id }];
        self.store.transact(allow, &[change_id], &update, |txn, [_to], [workspace]| {
||||||| base
        let update = [WorkspaceOp::Update { id: workspace_id }];
        self.store.transact(allow, &[], &[BranchOp::Update(change_id)], &update, |txn, [], [_to], [workspace]| {
=======
        self.transact_workspace(allow, workspace_id, Some(change_id), |txn, workspace| {
            let (workspace_id, change_id) = (workspace_id.into_owned(), change_id.to_owned());
>>>>>>> origin/record-actions
            // Untracked files are left where they are, so only changes to tracked ones are at risk.
            if workspace.status()? == Status::Modified {
                txn.check(Safeguard::Uncommitted { workspace: workspace_id.clone() });
            }
            let drop_local_changes = txn.allows(&SafeguardKind::Uncommitted);
            txn.defer(move |txn| {
                txn.workspace(workspace_id.to_ref())?.switch(txn.branch(&change_id)?, drop_local_changes)
            });
            Ok(())
        })
    }

    /// Whether a workspace sits at the default location for the change it holds, which names it
    /// as that change's own rather than one to switch between changes.
    pub fn workspace_is_dedicated(&self, workspace_id: WorkspaceIdRef<'_>) -> Result<bool> {
        let (path, held) = self.store.query(|txn| {
            let workspace = txn.workspace(workspace_id)?;
            Ok((workspace.path().to_owned(), workspace.change().cloned()))
        })?;
        let Some(held) = held else { return Ok(false) };
        let path = fs::canonicalize(path)?;
        // A default location that does not exist cannot be where the workspace is.
        Ok(fs::canonicalize(self.default_workspace_path(&held)?).is_ok_and(|default| default == path))
    }
}
