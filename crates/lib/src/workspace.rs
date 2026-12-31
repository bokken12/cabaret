use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use cabaret_types::{
    ChangeId, ChangeIdRef, RepoPath, Result, WorkspaceId, WorkspaceIdRef,
    safeguard::{Safeguard, SafeguardKind},
};
use gix::bstr::ByteSlice;

use crate::{
    cabaret::{Audience, Cabaret},
    concerns::{CheckedOutAt, WorkspaceRole, checked_out_at},
    transaction::{ChangeOp, Status, Transaction, Workspace},
};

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

    /// Run `f` on `workspace_id`'s workspace under the lock of the change it holds, which guards
    /// its files and HEAD, and that of `also`. Which lock to take is only known by reading what
    /// the workspace holds, so it may have switched by the time the lock is held.
    // TODO-someday(joel): a workspace with a detached HEAD holds no change, so nothing guards it
    fn transact_workspace<T>(
        &self,
        allow: &BTreeSet<SafeguardKind>,
        workspace_id: WorkspaceIdRef<'_>,
        also: Option<&ChangeIdRef>,
        f: impl for<'txn> FnOnce(&'txn Transaction<'txn>, &'txn Workspace<'txn>) -> Result<T>,
    ) -> Result<T> {
        let held = self.store.query(|txn| Ok(txn.workspace(workspace_id)?.change().cloned()))?;
        let changes: BTreeSet<&ChangeIdRef> = held.as_deref().into_iter().chain(also).collect();
        let changes: Vec<_> = changes.into_iter().map(ChangeOp::Update).collect();
        self.store.transact_(allow, &changes, |txn, _| {
            let workspace = txn.workspace(workspace_id)?;
            if workspace.change() != held.as_ref() {
                Err(format!("nothing was done: another command switched workspace {workspace_id} to a different change at the same time; try again"))?;
            }
            f(txn, workspace)
        })
    }

    pub fn workspace_holding(&self, change_id: &ChangeIdRef) -> Result<Option<WorkspaceId>> {
        self.store.query(|txn| {
            txn.tip(change_id)?;
            txn.workspace_holding(change_id)
        })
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

    /// The submodules `workspace_id` has no clone of, which are left to the user to ask for.
    pub fn uncloned_submodules(&self, workspace_id: WorkspaceIdRef<'_>) -> Result<BTreeSet<RepoPath>> {
        self.store.query(|txn| txn.workspace(workspace_id)?.uncloned_submodules())
    }

    /// Create a workspace holding `change_id` at `path`, or the default location, and return
    /// where it was made. Declaring the change keeps it still while the files are written.
    pub fn workspace_add(&self, change_id: &ChangeIdRef, path: Option<PathBuf>) -> Result<PathBuf> {
        let path = match path {
            Some(path) => std::path::absolute(path)?,
            None => default_workspace_path(&self.store.repo.to_thread_local(), change_id)?,
        };
        self.store.update(&BTreeSet::new(), change_id, |txn, _change| {
            txn.check_branch(change_id)?;
            let (path, change_id) = (path.clone(), change_id.to_owned());
            txn.defer(move |txn| Workspace::create(txn, &path, &change_id));
            Ok(())
        })?;
        Ok(path)
    }

    /// Remove `workspace_id`; allowing uncommitted changes deletes them with it.
    pub fn workspace_remove(&self, workspace_id: WorkspaceIdRef<'_>, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        if workspace_id == WorkspaceIdRef::Main {
            Err("the main workspace cannot be removed")?;
        }
        self.transact_workspace(allow, workspace_id, None, |txn, workspace| {
            let workspace_id = workspace_id.into_owned();
            workspace.check_delete()?;
            txn.defer(move |txn| txn.workspace(workspace_id.to_ref())?.delete());
            Ok(())
        })
    }

    pub fn workspace_prune(&self) -> Result<Prune> {
        let archived = self.store.query(|txn| {
            let mut archived = BTreeMap::new();
            for workspace in txn.workspaces()? {
                if let Some(change) = txn.workspace(workspace.to_ref())?.change()
                    && txn.logged(change)?.archived
                {
                    archived.insert(workspace, change.clone());
                }
            }
            Ok(archived)
        })?;
        let mut prune = Prune::default();
        for (workspace, change) in archived {
            let removed = self.store.update(&BTreeSet::new(), &change, |txn, held| {
                if held.workspace()?.as_ref() != Some(&workspace) {
                    Err(format!("{change} is no longer checked out here"))?;
                }
                if !held.archived {
                    Err(format!("{change} is no longer archived"))?;
                }
                txn.workspace(workspace.to_ref())?.check_delete()?;
                let workspace = workspace.clone();
                txn.defer(move |txn| txn.workspace(workspace.to_ref())?.delete());
                Ok(())
            });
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
        self.transact_workspace(allow, workspace_id, Some(change_id), |txn, workspace| {
            txn.check_branch(change_id)?;
            let (workspace_id, change_id) = (workspace_id.into_owned(), change_id.to_owned());
            // Untracked files are left where they are, so only changes to tracked ones are at risk.
            if workspace.status()? == Status::Modified {
                txn.check(Safeguard::Uncommitted { workspace: workspace_id.clone() });
            }
            txn.defer(move |txn| txn.workspace(workspace_id.to_ref())?.switch(&change_id));
            Ok(())
        })
    }

    /// Whether a workspace sits at the default location for the change it holds, which names it
    /// as that change's own rather than one to switch between changes.
    pub fn workspace_is_dedicated(&self, workspace_id: WorkspaceIdRef<'_>) -> Result<bool> {
        self.store.query(|txn| Ok(is_dedicated(txn, txn.workspace(workspace_id)?)))
    }

    /// The workspace that was `change_id`'s own, when that is archived and so has no more use for it.
    pub fn workspace_left_over(&self, change_id: &ChangeIdRef) -> Result<Option<CheckedOutAt>> {
        if self.audience == Audience::Elsewhere {
            return Ok(None);
        }
        self.store.query(|txn| {
            let archived = txn.change(change_id)?.archived;
            Ok(checked_out_at(txn, |id| archived && **id == *change_id)?
                .into_values()
                .find(|at| at.role == WorkspaceRole::Dedicated))
        })
    }
}

/// See [`Cabaret::workspace_is_dedicated`].
pub(crate) fn is_dedicated(txn: &Transaction<'_>, workspace: &Workspace<'_>) -> bool {
    let Some(held) = workspace.change() else { return false };
    // Where there is no default location, or nothing at it, it cannot be where the workspace is.
    let default = default_workspace_path(&txn.repo, held).and_then(|path| Ok(fs::canonicalize(path)?));
    default.is_ok_and(|default| fs::canonicalize(workspace.path()).is_ok_and(|path| path == default))
}

/// Beside the main workspace as `<name>-<change>`, so checkouts of several repositories can
/// share a parent directory. A bare repository has no main workspace; its workspaces go
/// beside its git dir as `<change>`, in the project directory a `.git` file marks as its own.
fn default_workspace_path(repo: &gix::Repository, change_id: &ChangeIdRef) -> Result<PathBuf> {
    let main = repo.main_repo()?;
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
