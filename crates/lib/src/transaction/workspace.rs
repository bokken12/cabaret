//! Workspaces: the working directories of the repository, each holding at most one checked-out
//! change. Git refuses to check one branch out twice, so a change has at most one workspace.
//! When a change's branch moves, its workspace must move with it, or git would show the whole
//! change as undone locally.
// TODO(joel): this file is not as well reviewed as it could be
// TODO-someday(joel): The sort of dedicated-workspace workflow encouraged by Cabaret can be fairly expensive in terms
// of disk space and even just cold builds. Perhaps we could encourage some sort of copy-on-write scheme?

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs, io,
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use cabaret_types::{
    ChangeId, ChangeIdRef, ChangedFile, Pathspec, RepoPath, Result, RevisionId, TreeId, WorkspaceId, WorkspaceIdRef,
    safeguard::Safeguard,
};
use gix::{
    ObjectId, Repository, Tree,
    bstr::{BStr, BString, ByteSlice},
    fs::SharedPermissions,
    index::entry::{Flags, Mode, Stage, Stat},
    merge::blob::builtin_driver::text::Labels,
    objs::tree::EntryKind,
    refs::{
        Target,
        transaction::{Change as RefChange, LogChange, PreviousValue, RefEdit, RefLog},
    },
    status::{Submodule, UntrackedFiles, index_worktree::Item, tree_index::TrackRenames},
    submodule::config::Ignore,
};
use nonempty_collections::NEBTreeSet;

use super::{Change, Transaction, merge, submodule, tree};

/// A workspace as a transaction first saw it: where it is and what it has checked out. A
/// transaction's body only reads it; what writes its files or HEAD is deferred until the refs
/// are written, see [`Transaction::defer`].
pub struct Workspace<'txn> {
    txn: &'txn Transaction<'txn>,
    id: WorkspaceId,
    path: PathBuf,
    change: Option<ChangeId>,
}

impl fmt::Debug for Workspace<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Workspace")
            .field("id", &self.id)
            .field("path", &self.path)
            .field("change", &self.change)
            .finish()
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
        let change = match repo.head_name()? {
            Some(name) => Some(name.shorten().to_str()?.parse()?),
            None => None,
        };
        let path = repo.workdir().ok_or_else(|| format!("workspace {id} has no working directory"))?.to_owned();
        Ok(Self { txn, id: id.into_owned(), path, change })
    }

    pub fn id(&self) -> WorkspaceIdRef<'_> { self.id.to_ref() }

    /// The change checked out here, or `None` when HEAD is detached.
    pub fn change(&self) -> Option<&ChangeId> { self.change.as_ref() }

    /// The working directory, which may be missing if it was moved or deleted outside git.
    pub fn path(&self) -> &Path { &self.path }

    /// The repository as seen from this workspace: its HEAD, index, and working directory.
    fn repo(&self) -> Result<Repository> { open(&self.txn.repo, self.id()) }

    /// Make a working directory at `path` and git's record of it, then fill it with the files of
    /// `change_id`, which it holds, as `git worktree add` does.
    pub fn create(txn: &'txn Transaction<'txn>, path: &Path, change_id: &ChangeIdRef) -> Result<()> {
        if let Some(holder) = txn.workspace_holding(change_id)? {
            Err(format!("{change_id} is already checked out in workspace {holder}"))?;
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
        txn.make_branch(change_id)?;
        fs::write(admin.join("commondir"), "../..\n")?;
        fs::write(admin.join("gitdir"), format!("{}\n", path.join(".git").display()))?;
        fs::write(admin.join("HEAD"), format!("ref: {}\n", change_id.branch_ref().as_bstr()))?;
        fs::write(path.join(".git"), format!("gitdir: {}\n", admin.display()))?;
        Self::load(txn, WorkspaceIdRef::Linked(id.as_bstr()))?.populate(txn.tip(change_id)?)
    }

    /// Fill the working directory, which holds no checked-out files, with `tip`'s.
    pub fn populate(&self, tip: RevisionId) -> Result<()> {
        let repo = self.repo()?;
        let written = self.write_files(&repo, &repo.empty_tree(), &repo.find_commit(tip)?.tree()?)?;
        self.update_submodules(&written)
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

    /// Check out `to` in place of what is held, dropping local changes to tracked files and
    /// leaving untracked ones be. Whether those changes may go is for the caller to have settled.
    pub fn switch(&self, to: &ChangeIdRef) -> Result<()> {
        if self.change().is_some_and(|held| **held == *to) {
            return Ok(());
        }
        if let Some(holder) = self.txn.workspace_holding(to)? {
            Err(format!("{to} is already checked out in workspace {holder}"))?;
        }
        self.txn.make_branch(to)?;
        self.discard_tracked()?;
        let repo = self.repo()?;
        let from = repo.head_commit()?.tree()?;
        let written = self.write_files(&repo, &from, &repo.find_commit(self.txn.tip(to)?)?.tree()?)?;
        repo.edit_reference(RefEdit {
            change: RefChange::Update {
                log: LogChange {
                    mode: RefLog::AndReference,
                    force_create_reflog: false,
                    message: "cabaret: switch".into(),
                },
                expected: PreviousValue::Any,
                new: Target::Symbolic(to.branch_ref()),
            },
            name: "HEAD".try_into()?,
            deref: false,
        })?;
        self.update_submodules(&written)
    }

    /// How the files differ from HEAD's.
    pub fn status(&self) -> Result<Status> {
        let repo = self.repo()?;
        status(&repo, &repo.head_commit()?.tree()?)
    }

    /// Check the safeguards on [`Self::delete`], for what would be lost with the workspace.
    pub fn check_delete(&self) -> Result<()> {
        if self.status()? != Status::Clean {
            self.txn.check(Safeguard::Uncommitted { workspace: self.id.clone() });
        }
        // The repositories of a workspace's submodules are its own, and go with it.
        let repo = self.repo()?;
        let mut unpushed = BTreeSet::new();
        for path in submodules(&repo)?.into_keys() {
            if let Some(submodule) = submodule::open(&repo, path.as_ref())?
                && submodule::has_unpublished(&submodule)?
            {
                unpushed.insert(RepoPath::from_bytes(path.as_ref())?);
            }
        }
        if let Some(submodules) = NEBTreeSet::try_from_set(unpushed) {
            self.txn.check(Safeguard::UnpushedSubmodules { submodules });
        }
        Ok(())
    }

    /// Delete git's record of the working directory and then the directory, as `git worktree
    /// remove` does, along with whatever local changes and untracked files it holds: whether
    /// those may go is for the caller to have settled. The record goes first, so a tool writing
    /// into the directory mid-removal leaves a stray directory rather than a workspace missing
    /// its files.
    pub fn delete(&self) -> Result<()> {
        if self.id == WorkspaceId::Main {
            Err("the main workspace cannot be removed")?;
        }
        let repo = self.repo()?;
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

    /// Move the files from `from` to `tip`, where `change_id` now is, merging in local changes and
    /// leaving conflict markers where they collide. The index goes to the tip, so staged changes
    /// stay only on disk.
    pub fn fast_forward(&self, from: RevisionId, change_id: &ChangeIdRef, tip: RevisionId) -> Result<()> {
        let repo = self.repo()?;
        let (disk, merged) = merge_local_changes(&repo, from, change_id, tip)?;
        let (written, _) = self.write_paths(&repo, &disk, &merged)?;
        write_index(&repo, &repo.find_commit(tip)?.tree()?, &written)?;
        self.update_submodules(&written)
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
        tree::changed_files(&repo, Some(&head), &repo.find_tree(saved.0)?)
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
        self.update_submodules(&written)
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

    /// The submodules not cloned here.
    pub fn uncloned_submodules(&self) -> Result<BTreeSet<RepoPath>> {
        let repo = self.repo()?;
        let mut uncloned = BTreeSet::new();
        for submodule in repo.submodules()?.into_iter().flatten() {
            if submodule.index_id()?.is_some() && submodule.open()?.is_none() {
                uncloned.insert(RepoPath::from_bytes(submodule.path()?.as_ref())?);
            }
        }
        Ok(uncloned)
    }

    /// Check out the submodules among `written` at the commits the index now records, along with
    /// any that had fallen behind. Which to clone is left to the user, as many go unused.
    fn update_submodules(&self, written: &gix::index::State) -> Result<()> {
        // Opened afresh, to read the index and `.gitmodules` just written.
        let repo = self.repo()?;
        let (mut half_cloned, mut outdated) = (Vec::new(), Vec::new());
        for (path, recorded) in submodules(&repo)? {
            if submodule::half_cloned(&repo, path.as_ref())? {
                half_cloned.push(path);
                continue;
            }
            let head = match submodule::open(&repo, path.as_ref())? {
                Some(submodule) => submodule.head()?.id().map(gix::Id::detach),
                None => None,
            };
            if head != Some(recorded)
                && (written.entry_by_path(path.as_ref()).is_some()
                    || submodule::moved(&repo, path.as_ref(), recorded)?.is_none())
            {
                outdated.push(path);
            }
        }
        // Unforced, git takes one already at the right commit to be checked out.
        submodule::update(&repo, &half_cloned, true)?;
        submodule::update(&repo, &outdated, false)
    }

    /// Write the paths that differ between `from`, which the files are at, and `to`, and an
    /// index at `to`, returning index entries for the files written.
    fn write_files(&self, repo: &Repository, from: &Tree<'_>, to: &Tree<'_>) -> Result<gix::index::State> {
        let (written, _) = self.write_paths(repo, from, to)?;
        write_index(repo, to, &written)?;
        Ok(written)
    }

    /// Write the paths that differ between `from`, which the files are at, and `to`, returning
    /// index entries for the files written and the paths whose files were removed. A submodule
    /// written is only given its directory, for [`Self::update_submodules`] to fill.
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
            let bump = matches!(&change, Modification { previous_entry_mode, entry_mode, .. }
                if previous_entry_mode.is_commit() && entry_mode.is_commit());
            if let Deletion { location, entry_mode: from, .. }
            | Modification { location, previous_entry_mode: from, .. } = &change
                && !bump
            {
                let path = workdir.join(gix::path::from_bstr(location)?);
                match from.is_commit() {
                    true => submodule::remove(repo, location.as_ref())?,
                    false => fs::remove_file(&path)?,
                }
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
        for entry in written.entries().iter().filter(|entry| entry.mode == Mode::COMMIT) {
            fs::create_dir_all(workdir.join(gix::path::from_bstr(entry.path(&written))?))?;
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

/// The submodules in `repo`'s index that have been cloned, checked out now or not, with the commit
/// recorded for each.
fn submodules(repo: &Repository) -> Result<BTreeMap<BString, ObjectId>> {
    let mut recorded = BTreeMap::new();
    for submodule in repo.submodules()?.into_iter().flatten() {
        if let Some(commit) = submodule.index_id()?
            && submodule.open()?.is_some()
        {
            recorded.insert(submodule.path()?, commit);
        }
    }
    Ok(recorded)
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

/// What is on disk, and that merged with `change_id`'s `tip` from `from`, the revision the files
/// are at.
fn merge_local_changes<'repo>(
    repo: &'repo Repository,
    from: RevisionId,
    change_id: &ChangeIdRef,
    tip: RevisionId,
) -> Result<(Tree<'repo>, Tree<'repo>)> {
    let from = repo.find_commit(from)?.tree_id()?;
    let to = repo.find_commit(tip)?.tree()?;
    let disk = repo.find_tree(disk_tree(repo, &[])?.0.0)?;
    let labels =
        Labels { ancestor: Some("base".into()), current: Some("local".into()), other: Some(change_id.as_bstr()) };
    let merged = merge::trees(repo, from.detach(), &disk, &to, labels)?.tree;
    Ok((disk, repo.find_tree(merged)?))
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
        } else if file_type.is_dir() && old.entry_by_path(path.as_ref()).is_some_and(|old| old.mode == Mode::COMMIT) {
            let submodule = submodule::open(repo, path.as_ref())?.ok_or_else(|| format!("{path} has no repository"))?;
            editor.upsert(path.as_bstr(), EntryKind::Commit, submodule.head_id()?)?;
            continue;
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

/// The paths at which the working directory differs from the index, within `patterns`. A submodule
/// differs only by the commit it is at, since that is all a commit here can record of it.
fn changed_paths(repo: &Repository, patterns: impl IntoIterator<Item = BString>) -> Result<Vec<BString>> {
    use gix::{
        dir::entry::{Kind, Status},
        status::plumbing::index_as_worktree::{Change, EntryStatus},
    };
    let items = repo
        .status(gix::progress::Discard)?
        .untracked_files(UntrackedFiles::Files)
        .index_worktree_rewrites(None)
        .index_worktree_submodules(Submodule::Given { ignore: Ignore::Dirty, check_dirty: true })
        .into_index_worktree_iter(patterns)?;
    let mut paths = Vec::new();
    for item in items {
        match item? {
            Item::Modification { rela_path, status, .. } => match status {
                EntryStatus::NeedsUpdate(_) => {}
                EntryStatus::Conflict { .. } => Err(format!("{rela_path} is conflicted in the index"))?,
                EntryStatus::Change(Change::SubmoduleModification(submodule)) => {
                    if submodule_moved(repo, rela_path.as_ref(), &submodule)? {
                        paths.push(rela_path);
                    }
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

/// Whether `submodule`, at `path`, is at a commit someone moved it to; see [`submodule::moved`].
fn submodule_moved(repo: &Repository, path: &BStr, submodule: &gix::submodule::Status) -> Result<bool> {
    let recorded = submodule.index_id.expect("a submodule found through the index is in it");
    Ok(submodule::moved(repo, path, recorded)?.is_some())
}

/// How `repo`'s index and working directory differ from `tree`.
fn status(repo: &Repository, tree: &Tree<'_>) -> Result<Status> {
    use gix::status::plumbing::index_as_worktree::{Change, EntryStatus};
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
        .index_worktree_submodules(Submodule::AsConfigured { check_dirty: false })
        .into_index_worktree_iter(Vec::new())?;
    for item in items {
        match item? {
            Item::DirectoryContents { entry, .. } if entry.status == gix::dir::entry::Status::Untracked => {
                untracked = true;
            }
            Item::Modification {
                rela_path,
                status: EntryStatus::Change(Change::SubmoduleModification(submodule)),
                ..
            } => {
                if submodule::half_cloned(repo, rela_path.as_ref())? {
                    continue;
                }
                if submodule_moved(repo, rela_path.as_ref(), &submodule)? {
                    return Ok(Status::Modified);
                }
                for change in submodule.changes.iter().flatten() {
                    match change {
                        gix::status::Item::IndexWorktree(Item::DirectoryContents { .. }) => untracked = true,
                        _ => return Ok(Status::Modified),
                    }
                }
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

impl<'txn> Change<'txn> {
    /// The workspace with this change checked out, which it must have. Under the change's lock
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
        let from = txn.tip(self.id())?;
        let Some(workspace) = self.workspace()? else { return Ok(()) };
        if from == self.tip {
            return Ok(());
        }
        txn.workspace(workspace.to_ref())?.check_settled()?;
        let (id, tip) = (self.id().to_owned(), self.tip);
        txn.defer(move |txn| txn.workspace(workspace.to_ref())?.fast_forward(from, &id, tip));
        Ok(())
    }

    /// The workspace with this change checked out, if any.
    pub fn workspace(&self) -> Result<Option<WorkspaceId>> { self.txn().workspace_holding(self.id()) }
}

impl<'txn> Transaction<'txn> {
    /// Whether git is partway through an operation in any workspace. A rebase leaves HEAD detached
    /// until it is done, when it moves the branch it began on.
    pub fn git_operating(&'txn self) -> Result<bool> {
        for workspace in self.workspaces()? {
            if self.workspace(workspace.to_ref())?.repo()?.state().is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The workspace with `change_id` checked out, if any.
    pub fn workspace_holding(&'txn self, change_id: &ChangeIdRef) -> Result<Option<WorkspaceId>> {
        for workspace in self.workspaces()? {
            if self.workspace(workspace.to_ref())?.change().is_some_and(|change| **change == *change_id) {
                return Ok(Some(workspace));
            }
        }
        Ok(None)
    }
}
