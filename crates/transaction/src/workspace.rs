//! Workspaces: the working directories of the repository, each holding at most one checked-out
//! change. Git refuses to check one branch out twice, so a change has at most one workspace.
//! When a change's branch moves, its workspace must move with it, or git would show the whole
//! change as undone locally.
// TODO(joel): this file is not as well reviewed as it could be
// TODO-someday(joel): The sort of dedicated-workspace workflow encouraged by Cabaret can be fairly expensive in terms
// of disk space and even just cold builds. Perhaps we could encourage some sort of copy-on-write scheme?

use std::{
    collections::BTreeSet,
    fmt, fs, io,
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use cabaret_types::{
    ChangeId, ChangedFile, Pathspec, RepoPath, Result, RevisionId, TreeId, WorkspaceId, WorkspaceIdRef,
};
use gix::{
    Repository, Tree,
    bstr::{BString, ByteSlice},
    fs::SharedPermissions,
    index::entry::{Flags, Stage, Stat},
    merge::blob::builtin_driver::text::Labels,
    objs::tree::EntryKind,
    refs::{
        Target,
        transaction::{Change as RefChange, LogChange, PreviousValue, RefEdit, RefLog},
    },
    status::{UntrackedFiles, index_worktree::Item, tree_index::TrackRenames},
};

use crate::{branch::Branch, transaction::Transaction, tree};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Change(ChangeId),
    Detached(RevisionId),
}

impl Head {
    fn checked_out(workspace_repo: &Repository) -> Result<Self> {
        Ok(match workspace_repo.head_name()? {
            Some(name) => Head::Change(name.shorten().to_str()?.parse()?),
            None => Head::Detached(RevisionId(workspace_repo.head_id()?.detach())),
        })
    }
}

/// A workspace as a transaction first saw it: where it is and what it has checked out. A
/// transaction's body only reads it; what writes its files or HEAD is deferred until the refs
/// are written, see [`Transaction::defer`].
pub struct Workspace<'txn> {
    txn: &'txn Transaction<'txn>,
    id: WorkspaceId,
    path: PathBuf,
    head: Head,
}

impl fmt::Debug for Workspace<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Workspace").field("id", &self.id).field("path", &self.path).field("head", &self.head).finish()
    }
}

/// How a working directory and index differ from a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Clean,
    /// Only files the tree does not have.
    Untracked,
    Modified,
}

impl<'txn> Workspace<'txn> {
    pub fn load(txn: &'txn Transaction<'txn>, id: WorkspaceIdRef<'_>) -> Result<Self> {
        let repo = open(&txn.repo, id)?;
        let head = Head::checked_out(&repo)?;
        let path = repo.workdir().ok_or_else(|| format!("workspace {id} has no working directory"))?.to_owned();
        Ok(Self { txn, id: id.into_owned(), path, head })
    }

    pub fn id(&self) -> WorkspaceIdRef<'_> { self.id.to_ref() }

    /// The change checked out here, or `None` when HEAD is detached.
    pub fn change(&self) -> Option<&ChangeId> {
        match &self.head {
            Head::Change(id) => Some(id),
            Head::Detached(_) => None,
        }
    }

    /// The working directory, which may be missing if it was moved or deleted outside git.
    pub fn path(&self) -> &Path { &self.path }

    /// The repository as seen from this workspace: its HEAD, index, and working directory.
    fn repo(&self) -> Result<Repository> { open(&self.txn.repo, self.id()) }

    /// Make a working directory at `path` and git's record of it, then fill it with the files of
    /// `branch`, which it holds, as `git worktree add` does.
    pub fn create(txn: &'txn Transaction<'txn>, path: &Path, branch: &Branch<'_>) -> Result<()> {
        if let Some(holder) = branch.workspace()? {
            Err(format!("{} is already checked out in workspace {holder}", branch.id()))?;
        }
        let WorkspaceId::Linked(id) = WorkspaceId::linked_at(path)? else {
            unreachable!("a path names a linked workspace")
        };
        // Canonical, as a linked workspace reaches its common dir through `..` segments that
        // stop resolving once that workspace is removed.
        let common_dir = fs::canonicalize(txn.repo.common_dir())?;
        let worktrees = common_dir.join("worktrees");
        let admin = worktrees.join(gix::path::from_bstr(id.as_bstr())?);
        if admin.exists() {
            Err(format!("workspace {id} already exists"))?;
        }
        fs::create_dir_all(path)?;
        if path.read_dir()?.next().is_some() {
            Err(format!("{} is not empty", path.display()))?;
        }
        fs::create_dir_all(&worktrees)?;
        // No lock covers a workspace yet to be made, so making its record is what claims the id.
        fs::create_dir(&admin).map_err(|error| format!("workspace {id} already exists: {error}"))?;
        fs::write(admin.join("commondir"), "../..\n")?;
        fs::write(admin.join("gitdir"), format!("{}\n", path.join(".git").display()))?;
        fs::write(admin.join("HEAD"), format!("ref: {}\n", branch.id().branch_ref().as_bstr()))?;
        fs::write(path.join(".git"), format!("gitdir: {}\n", admin.display()))?;
        Self::load(txn, WorkspaceIdRef::Linked(id.as_bstr()))?.populate(branch.tip)
    }

    /// Fill the working directory, which holds no checked-out files, with `tip`'s.
    pub fn populate(&self, tip: RevisionId) -> Result<()> {
        let repo = self.repo()?;
        self.write_files(&repo, &repo.empty_tree(), &repo.find_commit(tip)?.tree()?)
    }

    /// Fail if anything on disk sits where [`Self::populate`] would write `tip`'s files, judged
    /// by the root of the tree alone so that a large one costs no more to check.
    pub fn check_unoccupied(&self, tip: RevisionId) -> Result<()> {
        for entry in self.txn.repo.find_commit(tip)?.tree()?.iter() {
            let name = entry?.filename().to_owned();
            if self.path.join(gix::path::from_bstr(name.as_bstr())?).symlink_metadata().is_ok() {
                Err(format!("{name} is in the way in workspace {}", self.id))?;
            }
        }
        Ok(())
    }

    /// Check out `to` in place of what is held. Local changes are refused rather than carried
    /// over, or those to tracked files dropped when `drop_local_changes`.
    pub fn switch(&self, to: &Branch<'_>, drop_local_changes: bool) -> Result<()> {
        if self.change().is_some_and(|held| **held == *to.id()) {
            return Ok(());
        }
        if let Some(holder) = to.workspace()? {
            Err(format!("{} is already checked out in workspace {holder}", to.id()))?;
        }
        if drop_local_changes {
            self.discard_tracked()?;
        }
        let repo = self.repo()?;
        let from = repo.head_commit()?.tree()?;
        if status(&repo, &from)? == Status::Modified {
            Err(format!("workspace {} has local changes", self.id))?;
        }
        self.write_files(&repo, &from, &repo.find_commit(to.tip)?.tree()?)?;
        repo.edit_reference(RefEdit {
            change: RefChange::Update {
                log: LogChange {
                    mode: RefLog::AndReference,
                    force_create_reflog: false,
                    message: "cabaret: switch".into(),
                },
                expected: PreviousValue::Any,
                new: Target::Symbolic(to.id().branch_ref()),
            },
            name: "HEAD".try_into()?,
            deref: false,
        })?;
        Ok(())
    }

    /// How the files differ from HEAD's.
    pub fn status(&self) -> Result<Status> {
        let repo = self.repo()?;
        status(&repo, &repo.head_commit()?.tree()?)
    }

    /// Delete git's record of the working directory and then the directory, as `git worktree
    /// remove` does. Only a workspace holding nothing of its own goes unless `drop_local_changes`:
    /// local changes and untracked files alike are lost. The record goes first, so a tool writing
    /// into the directory mid-removal leaves a stray directory rather than a workspace missing
    /// its files.
    pub fn delete(&self, drop_local_changes: bool) -> Result<()> {
        if self.id == WorkspaceId::Main {
            Err("the main workspace cannot be removed")?;
        }
        let repo = self.repo()?;
        match status(&repo, &repo.head_commit()?.tree()?)? {
            _ if drop_local_changes => {}
            Status::Modified => Err(format!("workspace {} has local changes", self.id))?,
            Status::Untracked => Err(format!("workspace {} has untracked files", self.id))?,
            Status::Clean => {}
        }
        fs::remove_dir_all(repo.git_dir())?;
        fs::remove_dir_all(&self.path).map_err(|error| {
            format!("workspace {} is removed, but deleting {} failed: {error}", self.id, self.path.display()).into()
        })
    }

    /// Fail if git is partway through an operation here, such as a conflicted merge, whose state
    /// in the index and git dir moving the files would scramble.
    pub fn check_settled(&self) -> Result<()> {
        let repo = self.repo()?;
        if let Some(operation) = repo.state() {
            Err(format!("workspace {} has a git operation in progress: {operation:?}", self.id))?;
        }
        if repo.index_or_empty()?.entries().iter().any(|entry| entry.stage() != Stage::Unconflicted) {
            Err(format!("workspace {} has conflicts in its index", self.id))?;
        }
        Ok(())
    }

    /// Move the files from `from` to `branch`'s tip, merging in local changes and leaving
    /// conflict markers where they collide. The index goes to the tip, so staged changes stay
    /// only on disk.
    pub fn fast_forward(&self, from: RevisionId, branch: &Branch<'_>) -> Result<()> {
        let repo = self.repo()?;
        let (disk, mut merge) = merge_local_changes(&repo, from, branch)?;
        let merged = repo.find_tree(merge.tree.write()?.detach())?;
        let (written, _) = self.write_paths(&repo, &disk, &merged)?;
        write_index(&repo, &repo.find_commit(branch.tip)?.tree()?, &written)
    }

    /// The files that differ between HEAD's tree and what is on disk at the paths `pathspecs`
    /// match, all when empty: exactly what [`Self::snapshot`] would commit.
    pub fn changed_files(&self, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.saved_changes(self.saved_tree(pathspecs)?)
    }

    /// The files that differ between HEAD's tree and `saved`, a [`Self::saved_tree`].
    pub fn saved_changes(&self, saved: TreeId) -> Result<Vec<ChangedFile>> {
        let repo = self.repo()?;
        let head = repo.head_tree_id()?.object()?.into_tree();
        // The overlay already holds only matching paths, so the diff need not filter again.
        tree::changed_files(&repo, Some(&head), &repo.find_tree(saved.0)?, &[])
    }

    /// The tree of what is on disk at the paths `pathspecs` match, all when empty, laid over
    /// HEAD's tree, as [`Self::snapshot`] would take it but leaving the index be. Only objects are written, so this is
    /// safe to run unlocked.
    pub fn saved_tree(&self, pathspecs: &[Pathspec]) -> Result<TreeId> { Ok(disk_tree(&self.repo()?, pathspecs)?.0) }

    /// Write an index at the tree of what is on disk at the paths `pathspecs` match, all when
    /// empty, laid over HEAD's tree: after a commit of those paths, HEAD's own. Whatever the
    /// index holds beyond HEAD counts as on disk too, since git tools stage there. Beyond that
    /// the index is only a stat cache of the working directory.
    pub fn snapshot(&self, pathspecs: &[Pathspec]) -> Result<()> {
        let repo = self.repo()?;
        let workdir = repo.workdir().expect("workspaces have working directories");
        let old = repo.index_or_empty()?;
        let (tree, hashed) = disk_tree(&repo, pathspecs)?;

        let mut index = repo.index_from_tree(&tree.0)?;
        for (entry, path) in index.entries_mut_with_paths() {
            entry.stat = match hashed.contains(path) {
                true => {
                    let disk = workdir.join(gix::path::from_bstr(path)?);
                    Stat::from_fs(&gix::index::fs::Metadata::from_path_no_follow(&disk)?)?
                }
                false => match old.entry_by_path(path) {
                    Some(previous) if previous.id == entry.id => previous.stat,
                    _ => Stat::default(),
                },
            };
        }
        index.write(gix::index::write::Options::default(), SharedPermissions::Umask)?;
        Ok(())
    }

    /// Put the paths `pathspecs` match, all when empty, back as HEAD has them, on disk and in the
    /// index, dropping their local changes.
    pub fn discard(&self, pathspecs: &[Pathspec]) -> Result<()> {
        let repo = self.repo()?;
        let disk = repo.find_tree(disk_tree(&repo, pathspecs)?.0.0)?;
        let (written, removed) = self.write_paths(&repo, &disk, &repo.head_tree()?)?;

        // The rest of the index may hold staged files of its own, so only the touched paths change.
        let mut index = (**repo.index_or_empty()?).clone();
        index.remove_tree();
        index.remove_entries(|_, path, _| removed.contains(path) || written.entry_by_path(path).is_some());
        for entry in written.entries() {
            index.dangerously_push_entry(entry.stat, entry.id, entry.flags, entry.mode, entry.path(&written));
        }
        index.sort_entries();
        index.write(gix::index::write::Options::default(), SharedPermissions::Umask)?;
        Ok(())
    }

    /// Put every tracked file back as HEAD has it, leaving untracked files be.
    fn discard_tracked(&self) -> Result<()> {
        let repo = self.repo()?;
        let index = repo.index_or_empty()?;
        let mut tracked = Vec::new();
        for path in changed_paths(&repo, Vec::new())? {
            if index.entry_by_path(path.as_ref()).is_some() {
                tracked.push(Pathspec::literal(&RepoPath::from_bytes(path.as_ref())?));
            }
        }
        // No pathspecs would discard everything.
        match tracked.is_empty() {
            true => Ok(()),
            false => self.discard(&tracked),
        }
    }

    /// Write the paths that differ between `from`, which the files are at, and `to`, and an
    /// index at `to`.
    fn write_files(&self, repo: &Repository, from: &Tree<'_>, to: &Tree<'_>) -> Result<()> {
        let (written, _) = self.write_paths(repo, from, to)?;
        write_index(repo, to, &written)
    }

    /// Write the paths that differ between `from`, which the files are at, and `to`, returning
    /// index entries for the files written and the paths whose files were removed.
    // TODO(joel): untracked files at paths `to` adds are overwritten; refuse or merge instead
    fn write_paths(
        &self,
        repo: &Repository,
        from: &Tree<'_>,
        to: &Tree<'_>,
    ) -> Result<(gix::index::State, BTreeSet<BString>)> {
        let workdir = repo.workdir().expect("workspaces have working directories");

        // gix checks out a whole index, so the files to write get one of their own.
        let mut written = gix::index::State::new(repo.object_hash());
        let mut removed = BTreeSet::new();
        for change in repo.diff_tree_to_tree(from, to, gix::diff::Options::default().with_rewrites(None))? {
            use gix::diff::tree_with_rewrites::Change::{Addition, Deletion, Modification, Rewrite};
            if change.entry_mode().is_tree() {
                continue;
            }
            if let Deletion { location, .. } | Modification { location, .. } = &change {
                let path = workdir.join(gix::path::from_bstr(location)?);
                fs::remove_file(&path)?;
                prune_empty_dirs(workdir, path.parent().expect("workspace files have a parent"));
                removed.insert(location.clone());
            }
            if let Addition { location, entry_mode, id, .. } | Modification { location, entry_mode, id, .. } = &change {
                written.dangerously_push_entry(
                    Stat::default(),
                    *id,
                    Flags::empty(),
                    (*entry_mode).into(),
                    location.as_bstr(),
                );
            }
            if let Rewrite { .. } = change {
                unreachable!("rewrite tracking is disabled");
            }
        }
        written.sort_entries();
        let outcome = gix::worktree::state::checkout(
            &mut written,
            workdir,
            repo.objects.clone().into_arc()?,
            &gix::progress::Discard,
            &gix::progress::Discard,
            &gix::interrupt::IS_INTERRUPTED,
            repo.checkout_options(gix::worktree::stack::state::attributes::Source::IdMappingThenWorktree)?,
        )?;
        if let Some(collision) = outcome.collisions.first() {
            Err(format!("{} is in the way in workspace {}", collision.path, self.id))?;
        }
        Ok((written, removed))
    }
}

impl Transaction<'_> {
    /// Every workspace: the main one unless the repository is bare, then each linked worktree.
    pub fn workspaces(&self) -> Result<Vec<WorkspaceId>> {
        let mut workspaces = Vec::new();
        if self.repo.main_repo()?.workdir().is_some() {
            workspaces.push(WorkspaceId::Main);
        }
        for proxy in self.repo.worktrees()? {
            workspaces.push(WorkspaceId::Linked(proxy.id()?.to_owned()));
        }
        Ok(workspaces)
    }

    /// The workspace this transaction's repository was opened in, or `None` when opened outside
    /// any, as at the root of a bare repository's project.
    pub fn current_workspace(&self) -> Result<Option<WorkspaceId>> {
        let Some(worktree) = self.repo.worktree() else { return Ok(None) };
        Ok(Some(match worktree.id()? {
            None => WorkspaceId::Main,
            Some(id) => WorkspaceId::Linked(id.to_owned()),
        }))
    }
}

/// Write an index at `tree`, keeping the stat data of `written` and the old index only where
/// they hold the same blob, since stat data lets status trust a file instead of rehashing it.
fn write_index(repo: &Repository, tree: &Tree<'_>, written: &gix::index::State) -> Result<()> {
    let old = repo.index_or_empty()?;
    let mut index = repo.index_from_tree(&tree.id)?;
    for (entry, path) in index.entries_mut_with_paths() {
        entry.stat = match written.entry_by_path(path).or_else(|| old.entry_by_path(path)) {
            Some(source) if source.id == entry.id => source.stat,
            _ => Stat::default(),
        };
    }
    index.write(gix::index::write::Options::default(), SharedPermissions::Umask)?;
    Ok(())
}

/// What is on disk, and that merged with `branch`'s tip from `from`, the revision the files are at.
fn merge_local_changes<'repo>(
    repo: &'repo Repository,
    from: RevisionId,
    branch: &Branch<'_>,
) -> Result<(Tree<'repo>, gix::merge::tree::Outcome<'repo>)> {
    let from = repo.find_commit(from)?.tree_id()?;
    let to = repo.find_commit(branch.tip)?.tree_id()?;
    let disk = repo.find_tree(disk_tree(repo, &[])?.0.0)?;
    let labels =
        Labels { ancestor: Some("base".into()), current: Some("local".into()), other: Some(branch.id().as_bstr()) };
    let merge = repo.merge_trees(from, disk.id, to, labels, tree::merge_options(repo)?)?;
    Ok((disk, merge))
}

/// The repository as seen from `workspace`: its HEAD, index, and working directory.
fn open(repo: &Repository, workspace: WorkspaceIdRef<'_>) -> Result<Repository> {
    match workspace {
        WorkspaceIdRef::Main => Ok(repo.main_repo()?),
        WorkspaceIdRef::Linked(id) => {
            let proxy = repo.worktree_proxy_by_id(id)?.ok_or_else(|| format!("no workspace {id}"))?;
            Ok(proxy.into_repo_with_possibly_inaccessible_worktree()?)
        }
    }
}

/// The tree of what is on disk at the paths `pathspecs` match, all when empty, laid over
/// HEAD's tree, with the paths whose blobs were read from disk. Whatever the index holds
/// beyond HEAD counts as on disk too, since git tools stage there. Only blobs are written,
/// which the object database keys by content, so this is safe to run unlocked.
fn disk_tree(repo: &Repository, pathspecs: &[Pathspec]) -> Result<(TreeId, BTreeSet<BString>)> {
    let workdir = repo.workdir().expect("workspaces have working directories");
    let head = repo.head_tree_id()?.detach();
    let old = repo.index_or_empty()?;
    let executable_bit = repo.filesystem_options()?.executable_bit;
    let (mut filters, attributes) = repo.filter_pipeline(None)?;
    let mut editor = repo.edit_tree(head)?;
    let patterns = || pathspecs.iter().map(|spec| spec.0.to_bstring());

    let mut pathspec = tree::pathspec_search(repo, pathspecs)?;
    repo.tree_index_status(&head, &old, Some(&mut pathspec), TrackRenames::Disabled, |change, _, _| {
        use gix::diff::index::ChangeRef::{Addition, Deletion, Modification, Rewrite};
        match change {
            Addition { location, entry_mode, id, .. } | Modification { location, entry_mode, id, .. } => {
                let mode = entry_mode
                    .to_tree_entry_mode()
                    .ok_or_else(|| gix::Error::from_error(gix::error::message!("{location} has no tree mode")))?;
                editor.upsert(location.as_ref(), mode.kind(), id.into_owned())?;
            }
            Deletion { location, .. } => {
                editor.remove(location.as_ref())?;
            }
            Rewrite { .. } => unreachable!("rewrite tracking is disabled"),
        }
        Ok(ControlFlow::Continue(()))
    })?;

    // Each changed path gets whatever is on disk there now, so a removal and a file gone
    // since the walk read the same.
    let mut hashed = BTreeSet::new();
    for path in changed_paths(repo, patterns())? {
        let relative = gix::path::from_bstr(path.as_bstr())?;
        let disk = workdir.join(&relative);
        let metadata = match disk.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                editor.remove(path.as_bstr())?;
                continue;
            }
            Err(error) => Err(error)?,
        };
        let file_type = metadata.file_type();
        // TODO-someday(joel): symlinks on a filesystem without them are committed as files
        let (kind, blob) = if file_type.is_symlink() {
            let target = gix::path::into_bstr(fs::read_link(&disk)?)?;
            (EntryKind::Link, repo.write_blob(target.as_ref())?)
        } else if file_type.is_file() {
            let content = filters.convert_to_git(fs::File::open(&disk)?, &relative, &attributes)?;
            let kind = match executable_bit && gix::fs::is_executable(&metadata) {
                true => EntryKind::BlobExecutable,
                false => EntryKind::Blob,
            };
            (kind, repo.write_blob_stream(content)?)
        } else if file_type.is_dir() {
            // a directory took the file's place; the walk emits the files within it
            editor.remove(path.as_bstr())?;
            continue;
        } else {
            Err(format!("{path} is not a file, symlink, or directory"))?
        };
        editor.upsert(path.as_bstr(), kind, blob)?;
        hashed.insert(path);
    }
    Ok((TreeId(editor.write()?.detach()), hashed))
}

/// The paths at which the working directory differs from the index, within `patterns`.
fn changed_paths(repo: &Repository, patterns: impl IntoIterator<Item = BString>) -> Result<Vec<BString>> {
    use gix::{
        dir::entry::{Kind, Status},
        status::plumbing::index_as_worktree::{Change, EntryStatus},
    };
    let items = repo
        .status(gix::progress::Discard)?
        .untracked_files(UntrackedFiles::Files)
        .index_worktree_rewrites(None)
        .into_index_worktree_iter(patterns)?;
    let mut paths = Vec::new();
    for item in items {
        match item? {
            Item::Modification { rela_path, status, .. } => match status {
                EntryStatus::NeedsUpdate(_) => {}
                EntryStatus::Conflict { .. } => Err(format!("{rela_path} is conflicted in the index"))?,
                EntryStatus::Change(Change::SubmoduleModification(_)) => {
                    Err(format!("{rela_path} is a submodule, which is not supported"))?;
                }
                EntryStatus::Change(Change::Removed | Change::Type { .. } | Change::Modification { .. })
                | EntryStatus::IntentToAdd => paths.push(rela_path),
            },
            // TODO-someday(joel): nested repositories are skipped, where git would embed them
            Item::DirectoryContents { entry, .. } => match (entry.status, entry.disk_kind) {
                (Status::Untracked, Some(Kind::File | Kind::Symlink)) => paths.push(entry.rela_path),
                _ => {}
            },
            Item::Rewrite { .. } => unreachable!("rewrite tracking is disabled"),
        }
    }
    Ok(paths)
}

/// How `repo`'s index and working directory differ from `tree`.
fn status(repo: &Repository, tree: &Tree<'_>) -> Result<Status> {
    let mut index_matches = true;
    repo.tree_index_status(&tree.id, &*repo.index_or_empty()?, None, TrackRenames::Disabled, |_, _, _| {
        index_matches = false;
        Ok(ControlFlow::Break(()))
    })?;
    if !index_matches {
        return Ok(Status::Modified);
    }
    let mut untracked = false;
    let items = repo
        .status(gix::progress::Discard)?
        .index_worktree_rewrites(None)
        .index_worktree_submodules(gix::status::Submodule::AsConfigured { check_dirty: true })
        .into_index_worktree_iter(Vec::new())?;
    for item in items {
        match item? {
            Item::DirectoryContents { entry, .. } if entry.status == gix::dir::entry::Status::Untracked => {
                untracked = true;
            }
            _ => return Ok(Status::Modified),
        }
    }
    Ok(if untracked { Status::Untracked } else { Status::Clean })
}

fn prune_empty_dirs(workdir: &Path, mut dir: &Path) {
    while dir != workdir && fs::remove_dir(dir).is_ok() {
        dir = dir.parent().expect("pruning stops at the workspace root");
    }
}

impl<'txn> Branch<'txn> {
    /// The workspace with this change checked out, which it must have. Under the branch's lock
    /// no other transaction can switch or remove it.
    pub fn checked_out(&self) -> Result<&'txn Workspace<'txn>> {
        let workspace =
            self.workspace()?.ok_or_else(|| format!("{} is not checked out in any workspace", self.id()))?;
        self.txn().workspace(workspace.to_ref())
    }

    /// Have the workspace holding this change, if any, follow the branch from its committed tip
    /// to the one it has now, once the transaction's refs are written; refused here if the
    /// workspace is not settled. For a transaction to call once the tip is final, unless the tip
    /// was made from the workspace's own files, which are then already at it.
    pub fn follow(&self) -> Result<()> {
        let txn = self.txn();
        // `self` is in flight, so its tip is the new one; the transaction's own copy is as committed.
        let from = txn.branch(self.id())?.tip;
        let Some(workspace) = self.workspace()? else { return Ok(()) };
        if from == self.tip {
            return Ok(());
        }
        txn.workspace(workspace.to_ref())?.check_settled()?;
        let (id, tip) = (self.id().to_owned(), self.tip);
        txn.defer(move |txn| txn.workspace(workspace.to_ref())?.fast_forward(from, &Branch::new(txn, id, tip)));
        Ok(())
    }

    /// The workspace with this change checked out, if any.
    pub fn workspace(&self) -> Result<Option<WorkspaceId>> {
        let txn = self.txn();
        for workspace in txn.workspaces()? {
            if txn.workspace(workspace.to_ref())?.change().is_some_and(|change| **change == *self.id()) {
                return Ok(Some(workspace));
            }
        }
        Ok(None)
    }
}
