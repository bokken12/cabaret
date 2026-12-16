use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::Duration,
};

use cabaret_config::{Hints, Prefix, SyncedAt};
use cabaret_page::{
    CheckedOut, DiffView, Diffed, Home, HomeDetail, HomeGraph, HomeNode, LastSync, NextStep, Page, Route, TabCounts,
    WorkspaceState,
};
use cabaret_transaction::{
    Branch, BranchOp, Landed, Metadata, Status, Store, Transaction, WorkspaceOp, pathspec_search,
};
use cabaret_types::{
    Actor, ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, FileDiff, FileVersion, Hunks, Identity, LineCounts,
    Pathspec, RepoPath, Result, Reviewing, RevisionId, Todo, ViewDiff,
    safeguard::{Safeguard, SafeguardKind},
};
use jiff::ZonedDateTime;
use nonempty_collections::{NEBTreeMap, NEBTreeSet, NonEmptyIterator, nebts};

/// Marks a project directory, one holding the bare repository `.bare` beside one workspace per
/// change, as the repository's own: git commands work from it and nothing else shares it.
const GITFILE: &str = "gitdir: ./.bare\n";

/// Beyond this many files a files page skips counting lines, so that a huge change lists quickly.
const COUNTED_FILES: usize = 100;

/// What [`Cabaret::rebase`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "napi", napi_derive::napi(object, object_from_js = false))]
pub struct Rebase {
    /// The parents merged in; empty when the change already contained them all.
    pub merged: BTreeSet<ChangeId>,
    /// Files the last merge left holding conflict markers, which stopped the rebase there.
    pub conflicts: BTreeSet<RepoPath>,
    /// Parents not reached because of the conflicts; rebasing again after resolving them continues.
    pub remaining: BTreeSet<ChangeId>,
}

/// Cabaret provides the external-facing interface, with actions at the level a porcelain performs.
pub struct Cabaret {
    pub(crate) store: Store,
    audience: Audience,
}

/// Where the people a repository's pages are rendered for are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Audience {
    /// At the device holding it, whose workspaces are theirs.
    #[default]
    Here,
    /// Elsewhere, reaching it as a server: what its device has checked out is not theirs to see.
    Elsewhere,
}

impl From<gix::ThreadSafeRepository> for Cabaret {
    fn from(repo: gix::ThreadSafeRepository) -> Self { Self { store: repo.into(), audience: Audience::default() } }
}

// TODO-someday(joel): it's a bit awkward to me how this file often mixes together metadata-level and file-level
// operations among others, I might want to either
// 1. Add a layer of abstraction on top of gix so that git operations are concisely described next to metadata edits
//    without either getting complexity?
// 2. Split up where these different pieces of logic live by file and/or impl block?
// 3. Other cleaning that allows this file to be more readable/skimmable?
impl Cabaret {
    /// The repository holding `dir`, acting as git's committer.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        Ok(Self { store: Store::open(dir)?, audience: Audience::default() })
    }

    /// The same repository acting as `actor`, who its writes are then attributed to and authored
    /// by, and whom its pages are rendered for.
    pub fn acting_as(&self, actor: Actor) -> Self {
        let store = Store { repo: self.store.repo.clone(), locks: self.store.locks.clone(), actor };
        Self { store, audience: self.audience }
    }

    /// The same repository with its pages rendered for `audience`.
    pub fn rendering_for(&self, audience: Audience) -> Self {
        Self { audience, ..self.acting_as(self.store.actor.clone()) }
    }

    /// A new repository at `dir`, made if need be, empty or cloned from `from`. An empty
    /// directory becomes a project directory, the bare repository `.bare` with room beside it
    /// for one workspace per change. One with contents becomes the main workspace of an empty
    /// repository, as `git init` makes; a clone needs an empty one.
    pub fn init(dir: &Path, from: Option<&str>) -> Result<()> {
        let dir = std::path::absolute(dir)?;
        fs::create_dir_all(&dir)?;
        if dir.read_dir()?.next().is_some() {
            if from.is_some() {
                Err(format!("{} is not empty", dir.display()))?;
            }
            gix::init(&dir)?;
            return Ok(());
        }
        match from {
            Some(url) => {
                // Bare clones otherwise mirror origin's branches as local ones; fetch keeps
                // those apart as remote-tracking refs.
                let (repo, _) = gix::prepare_clone_bare(url, dir.join(".bare"))?
                    .configure_remote(|remote| {
                        remote.with_refspecs(["+refs/heads/*:refs/remotes/origin/*"], gix::remote::Direction::Fetch)
                    })
                    .fetch_only(gix::progress::Discard, &gix::interrupt::IS_INTERRUPTED)?;
                track_origin_head(&repo)?;
            }
            None => {
                gix::init_bare(dir.join(".bare"))?;
            }
        }
        fs::write(dir.join(".git"), GITFILE)?;
        Ok(())
    }

    // Change operations

    pub fn changes(&self) -> Result<Vec<ChangeId>> { self.store.query(|txn| txn.changes()) }

    /// The title of every change that has one.
    pub fn titles(&self) -> Result<BTreeMap<ChangeId, String>> {
        self.store.query(|txn| {
            let mut titles = BTreeMap::new();
            for change in txn.changes()? {
                if let Some(title) = &txn.metadata(&change)?.title {
                    titles.insert(change, title.clone());
                }
            }
            Ok(titles)
        })
    }

    /// The change checked out where this instance was opened, if it was in a workspace with one.
    pub fn current_change(&self) -> Result<Option<ChangeId>> { self.store.query(|txn| txn.current_change()) }

    pub fn trunk(&self) -> Result<ChangeId> { self.store.query(|txn| txn.default_branch()) }

    pub fn resolve(&self, spec: &str) -> Result<RevisionId> { self.store.query(|txn| txn.resolve(spec)) }

    pub fn title(&self, change_id: &ChangeIdRef) -> Result<Option<String>> {
        self.store.query(|txn| Ok(txn.metadata(change_id)?.title.clone()))
    }

    pub fn snapshot(&self, change_id: &ChangeIdRef) -> Result<ChangeSnapshot> {
        self.store.query(|txn| txn.snapshot(change_id))
    }

    /// The first thing standing between `change_id` and landing, as this repository's identity
    /// is to take it; `None` for a change that cannot land.
    /// The parents of `change_id` that have moved on since it last took them in, none once it is
    /// archived.
    pub fn behind(&self, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
        self.store.query(|txn| behind(txn, change_id))
    }

    pub fn next_step(&self, change_id: &ChangeIdRef) -> Result<Option<NextStep>> {
        self.store.query(|txn| next_step(txn, change_id, &txn.identity()?))
    }

    /// The open changes with `change_id` as a parent, the inverse of `ChangeSnapshot::parents`.
    /// Archived changes are left out: every landed change keeps what it landed into forever.
    pub fn children(&self, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
        self.store.query(|txn| open_children(txn, change_id))
    }

    pub fn blob(&self, revision: RevisionId, path: &RepoPath) -> Result<Option<FileVersion>> {
        self.store.query(|txn| txn.blob(revision, path))
    }

    /// The file `diff` is of as each side has it, `None` where a side lacks it.
    pub fn sides(&self, diff: &FileDiff) -> Result<(Option<FileVersion>, Option<FileVersion>)> {
        let version = |revision: Option<RevisionId>, path: &RepoPath| -> Result<Option<FileVersion>> {
            let Some(revision) = revision else { return Ok(None) };
            Ok(Some(self.blob(revision, path)?.expect("a changed file is on the side it differs on")))
        };
        Ok((version(diff.before, diff.file.source())?, version(diff.after, diff.file.path())?))
    }

    pub fn base(&self, change_id: &ChangeIdRef) -> Result<RevisionId> {
        self.store.query(|txn| txn.branch(change_id)?.base(txn.metadata(change_id)?))
    }

    pub fn changed_files(&self, change_id: &ChangeIdRef, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.store.query(|txn| txn.branch(change_id)?.changed_files(txn.metadata(change_id)?, pathspecs))
    }

    /// The page `route` names, as this repository's identity sees it. A change's pages carry its
    /// tabs under their heading, which names the change the tabs are of.
    pub fn page(&self, route: &Route) -> Result<Page> {
        let (change_id, view, mut page) = match route {
            Route::Home { section } => return Page::home_section(&self.home(&self.identity()?)?, *section),
            Route::Show { change } => (change, None, self.show_page(change)?),
            Route::Files { view, change } => (change, Some(*view), self.files_page(change, *view, &[])?),
            Route::Land { change, commit } => {
                let mut page = self.land_page(change, *commit)?;
                page.insert(1, self.land_tabs(change, *commit, false)?);
                return Ok(page);
            }
            Route::LandFiles { change, commit } => {
                let mut page = self.land_files_page(change, *commit, &[])?;
                page.insert(1, self.land_tabs(change, *commit, true)?);
                return Ok(page);
            }
        };
        page.insert(1, self.change_tabs(change_id, view)?);
        Ok(page)
    }

    pub fn show_page(&self, change_id: &ChangeIdRef) -> Result<Page> {
        let hints = self.config::<Hints>()?.unwrap_or_default();
        self.store.query(|txn| {
            let change = txn.snapshot(change_id)?;
            let workspace = match (self.audience, &change.workspace) {
                (Audience::Elsewhere, _) => CheckedOut::Hidden,
                (Audience::Here, Some(workspace)) => CheckedOut::In(txn.workspace(workspace.to_ref())?.path()),
                (Audience::Here, None) => CheckedOut::Nowhere,
            };
            let mut page = Page::show(
                change_id,
                &change,
                workspace,
                next_step(txn, change_id, &txn.identity()?)?.as_ref(),
                &txn.identity()?,
                hints,
                &behind(txn, change_id)?,
            );
            page.append(Page::landed(&txn.branch(change_id)?.landed(txn.metadata(change_id)?)?));
            Ok(page)
        })
    }

    /// The files of `change_id` this repository's identity has left to review, restricted to
    /// `pathspecs` (all when empty); see [`review_diffs`].
    pub fn review_files(&self, change_id: &ChangeIdRef, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.store.query(|txn| {
            let diffs = review_diffs(txn.metadata(change_id)?, txn.branch(change_id)?, &txn.identity()?, pathspecs)?;
            Ok(diffs.into_iter().map(|diff| diff.file).collect())
        })
    }

    /// The files the workspace holding `change_id` has on disk that differ from the change's tip,
    /// restricted to `pathspecs` (all when empty): what [`Self::commit`] would record.
    pub fn workspace_files(&self, change_id: &ChangeIdRef, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        let workspace_id = self.workspace_of(change_id)?;
        self.store.query(|txn| txn.workspace(workspace_id.to_ref())?.changed_files(pathspecs))
    }

    /// The files `change_id`'s `view` diffs, restricted to `pathspecs` (all when empty).
    pub fn view_files(
        &self,
        change_id: &ChangeIdRef,
        view: DiffView,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<ChangedFile>> {
        match view {
            DiffView::Diff => self.changed_files(change_id, pathspecs),
            DiffView::Review => self.review_files(change_id, pathspecs),
            DiffView::Workspace => self.workspace_files(change_id, pathspecs),
        }
    }

    // TODO-someday(joel): I don't really liek page logic living here?
    pub fn files_page(&self, change_id: &ChangeIdRef, view: DiffView, pathspecs: &[Pathspec]) -> Result<Page> {
        let diff = self.view_diff(change_id, view, pathspecs)?;
        Ok(Page::files(change_id, self.title(change_id)?.as_deref(), view, &self.counted(diff)?))
    }

    /// Each file of `diff` with its line counts, where there are few enough files to count.
    fn counted(&self, diff: ViewDiff) -> Result<Vec<(ChangedFile, Option<LineCounts>)>> {
        let counted = diff.files.len() <= COUNTED_FILES;
        diff.files
            .into_iter()
            .map(|diff| {
                let counts = match counted {
                    true => {
                        let (before, after) = self.sides(&diff)?;
                        Some(LineCounts::new(before.as_ref(), after.as_ref()))
                    }
                    false => None,
                };
                Ok((diff.file, counts))
            })
            .collect()
    }

    /// The diffs of the files `change_id`'s `view` diffs, restricted to `pathspecs` (all when
    /// empty), under the change's tabs; see [`Page::diff`].
    // TODO-someday(joel): a huge diff makes a huge page; cut it short as `COUNTED_FILES` does counting.
    pub fn diff_page(&self, change_id: &ChangeIdRef, view: DiffView, pathspecs: &[Pathspec]) -> Result<Page> {
        let files = self.hunks(self.view_diff(change_id, view, pathspecs)?)?;
        let mut page = Page::diff(change_id, self.title(change_id)?.as_deref(), view, &files);
        page.insert(1, self.change_tabs(change_id, Some(view))?);
        Ok(page)
    }

    /// Each file of `diff` with its hunks.
    fn hunks(&self, diff: ViewDiff) -> Result<Vec<(ChangedFile, Hunks)>> {
        diff.files
            .into_iter()
            .map(|diff| {
                let (before, after) = self.sides(&diff)?;
                Ok((diff.file, Hunks::new(before.as_ref(), after.as_ref())))
            })
            .collect()
    }

    /// `change_id` as the land that `commit` made left it, over the changes that had landed in
    /// it; see [`Page::land`].
    pub fn land_page(&self, change_id: &ChangeIdRef, commit: RevisionId) -> Result<Page> {
        let mut page = Page::land(change_id, &self.land_snapshot(change_id, commit)?);
        let landed = self.store.query(|txn| {
            let (metadata, branch) = at_land(txn, change_id, commit)?;
            branch.landed(&metadata)
        })?;
        page.append(Page::landed(&landed));
        Ok(page)
    }

    /// The files the land of `change_id` that `commit` made brought, restricted to `pathspecs`
    /// (all when empty).
    pub fn land_files_page(&self, change_id: &ChangeIdRef, commit: RevisionId, pathspecs: &[Pathspec]) -> Result<Page> {
        let title = self.land_snapshot(change_id, commit)?.title;
        let files = self.counted(self.land_diff(change_id, commit, pathspecs)?)?;
        Ok(Page::files(change_id, title.as_deref(), Diffed::Land(commit), &files))
    }

    /// The diffs of the files the land of `change_id` that `commit` made brought, restricted to
    /// `pathspecs` (all when empty), under that land's tabs.
    pub fn land_diff_page(&self, change_id: &ChangeIdRef, commit: RevisionId, pathspecs: &[Pathspec]) -> Result<Page> {
        let title = self.land_snapshot(change_id, commit)?.title;
        let files = self.hunks(self.land_diff(change_id, commit, pathspecs)?)?;
        let mut page = Page::diff(change_id, title.as_deref(), Diffed::Land(commit), &files);
        page.insert(1, self.land_tabs(change_id, commit, true)?);
        Ok(page)
    }

    fn land_tabs(&self, change_id: &ChangeIdRef, commit: RevisionId, diffing: bool) -> Result<Page> {
        let files = self.land_diff(change_id, commit, &[])?.files.len();
        Ok(Page::land_tabs(change_id, commit, diffing, files, self.config::<Hints>()?.unwrap_or_default()))
    }

    /// The files `change_id`'s `view` diffs, restricted to `pathspecs` (all when empty), with the
    /// revisions holding both sides of each, all read at once. The workspace view's after side is
    /// what the workspace has saved, as a commit on the tip that no branch holds, so that it stays
    /// as it was read.
    pub fn view_diff(&self, change_id: &ChangeIdRef, view: DiffView, pathspecs: &[Pathspec]) -> Result<ViewDiff> {
        let workspace_id = match view {
            DiffView::Workspace if self.audience == Audience::Elsewhere => Err("workspaces are not shown here")?,
            DiffView::Workspace => Some(self.workspace_of(change_id)?),
            DiffView::Diff | DiffView::Review => None,
        };
        self.store.query(|txn| {
            let (metadata, branch) = (txn.metadata(change_id)?, txn.branch(change_id)?);
            let tip = branch.tip;
            let files = match view {
                DiffView::Diff => diffs(metadata, branch, pathspecs)?,
                DiffView::Review => review_diffs(metadata, branch, &txn.identity()?, pathspecs)?,
                DiffView::Workspace => {
                    let workspace = txn.workspace(workspace_id.as_ref().expect("looked up above").to_ref())?;
                    // One read of the disk, so every file listed is in the saved commit.
                    let tree = workspace.saved_tree(pathspecs)?;
                    let saved = txn.commit(tree, vec![tip], change_id.as_bstr())?;
                    workspace.saved_changes(tree)?.into_iter().map(|file| FileDiff::new(file, tip, saved)).collect()
                }
            };
            Ok(ViewDiff { tip, files })
        })
    }

    /// `change_id` as the land that `commit` made left it, whatever has become of it since, and
    /// checked out nowhere; see [`Metadata::at_land`].
    pub fn land_snapshot(&self, change_id: &ChangeIdRef, commit: RevisionId) -> Result<ChangeSnapshot> {
        self.store.query(|txn| {
            let (metadata, branch) = at_land(txn, change_id, commit)?;
            Ok(ChangeSnapshot { workspace: None, ..Transaction::snapshot_of(&metadata, &branch)? })
        })
    }

    /// What the land of `change_id` that `commit` made brought: the files it changed from its
    /// base to its tip as both then were, restricted to `pathspecs` (all when empty).
    pub fn land_diff(&self, change_id: &ChangeIdRef, commit: RevisionId, pathspecs: &[Pathspec]) -> Result<ViewDiff> {
        self.store.query(|txn| {
            let (metadata, branch) = at_land(txn, change_id, commit)?;
            Ok(ViewDiff { tip: branch.tip, files: diffs(&metadata, &branch, pathspecs)? })
        })
    }

    /// The `TODO`s of every kind on the lines `change_id` adds from its base to its tip, in file
    /// then line order. They are searched for anew each time, so there is nothing kept to fall
    /// out of date.
    pub fn added_todos(&self, change_id: &ChangeIdRef) -> Result<Vec<Todo>> {
        let mut todos = Vec::new();
        for diff in self.view_diff(change_id, DiffView::Diff, &[])?.files {
            let (before, after) = self.sides(&diff)?;
            todos.extend(Todo::added(diff.file.path(), before.as_ref(), after.as_ref()));
        }
        Ok(todos)
    }

    /// The `TODO`s of every kind anywhere in the files `change_id` has at its tip, searched for
    /// anew as [`Self::added_todos`] are.
    pub fn tree_todos(&self, change_id: &ChangeIdRef) -> Result<Vec<Todo>> {
        self.store.query(|txn| {
            let mut todos = Vec::new();
            txn.each_file(txn.branch(change_id)?.tip, |path, file| {
                todos.extend(Todo::added(&path, None, Some(&file)));
                Ok(())
            })?;
            Ok(todos)
        })
    }

    /// The tabs over `change_id`'s pages, with `view`'s showing (`None` for its show page).
    fn change_tabs(&self, change_id: &ChangeIdRef, view: Option<DiffView>) -> Result<Page> {
        let count = |view| -> Result<usize> { Ok(self.view_files(change_id, view, &[])?.len()) };
        let workspace = match self.audience {
            Audience::Elsewhere => CheckedOut::Hidden,
            Audience::Here => match self.workspace_holding(change_id)? {
                Some(_) => CheckedOut::In(count(DiffView::Workspace)?),
                None => CheckedOut::Nowhere,
            },
        };
        let counts = TabCounts { diff: count(DiffView::Diff)?, review: count(DiffView::Review)?, workspace };
        Ok(Page::change_tabs(change_id, view, counts, self.config::<Hints>()?.unwrap_or_default()))
    }

    /// The id a change named `name` is created under: `name` behind the configured prefix.
    fn claim(&self, name: &str) -> Result<ChangeId> {
        self.config::<Prefix>()?.unwrap_or_default().apply(name, &ZonedDateTime::now())
    }

    /// Create a change named `name` on `parent_ids`, returning its id. Safeguards not in `allow`
    /// refuse, before anything is merged.
    pub fn create(
        &self,
        name: &str,
        parent_ids: &NEBTreeSet<ChangeId>,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<ChangeId> {
        let change_id = self.claim(name)?;
        let (first, rest) = parent_ids.nonempty_iter().next();
        let tip = self.store.query(|txn| Ok(txn.branch(first)?.tip))?;
        let branches = [BranchOp::Insert { id: &change_id, tip }];
        self.store.transact(allow, &[&change_id], &branches, &[], |txn, [metadata], [branch], []| {
            for parent_id in rest {
                branch.merge(txn.branch(parent_id)?, "create")?;
            }
            metadata.title = Some(name.to_owned());
            metadata.parents = parent_ids.iter().cloned().collect();
            metadata.owners = BTreeSet::from([owner.clone()]);
            txn.check_parents_fixed(metadata)
        })?;
        Ok(change_id)
    }

    /// Create a change named `name` between `child_id` and its parents, returning its id.
    pub fn create_parent(
        &self,
        name: &str,
        child_id: &ChangeIdRef,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<ChangeId> {
        let change_id = self.claim(name)?;
        // TODO(joel): currently non-atomic to build tip
        let parents = self.store.query(|txn| Ok(txn.metadata(child_id)?.parents.clone()))?;
        let mut to_merge = parents.iter();
        let first = to_merge.next().ok_or_else(|| format!("{child_id} has no base to create a parent from"))?;

        let tip = self.store.query(|txn| Ok(txn.branch(first)?.tip))?;
        let branches = [BranchOp::Insert { id: &change_id, tip }];
        self.store.transact(allow, &[&change_id, child_id], &branches, &[], |txn, [change, child], [branch], []| {
            for parent_id in to_merge {
                branch.merge(txn.branch(parent_id)?, "create")?;
            }
            change.title = Some(name.to_owned());
            change.parents.clone_from(&parents);
            change.owners = BTreeSet::from([owner.clone()]);
            child.parents = BTreeSet::from([change_id.clone()]);
            Ok(())
        })?;
        Ok(change_id)
    }

    /// Record what the workspace holding `change_id` has on disk at the paths `pathspecs` match,
    /// all when empty, as a new commit on the change, returning it. The commit is named for the
    /// change and nothing more: commits are for the computer, not for reading.
    pub fn commit(
        &self,
        change_id: &ChangeIdRef,
        pathspecs: &[Pathspec],
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<RevisionId> {
        let workspace_id = self.workspace_of(change_id)?;
        let branches = [BranchOp::Update(change_id)];
        let workspaces = [WorkspaceOp::Update { id: workspace_id.to_ref() }];
        self.store.transact(allow, &[], &branches, &workspaces, |txn, [], [branch], [workspace]| {
            if txn.metadata(change_id)?.archived {
                Err(format!("{change_id} is archived"))?;
            }
            // The workspace was found before its lock was taken, so it may have switched since.
            if workspace.change().is_none_or(|held| **held != *change_id) {
                Err(format!("{change_id} is no longer checked out in workspace {workspace_id}"))?;
            }
            // The index is only staged once nothing refuses, so a refusal leaves the workspace be.
            let tree = workspace.saved_tree(pathspecs)?;
            if tree.0 == txn.repo.find_commit(branch.tip)?.tree_id()?.detach() {
                Err(format!("{change_id} has nothing to commit"))?;
            }
            let mut committed = branch.clone();
            committed.tip = txn.commit(tree, vec![branch.tip], change_id.as_bstr())?;
            let parents = &txn.metadata(change_id)?.parents;
            let before = branch.conflicted_files(parents)?;
            let added = committed.conflicted_files(parents)?.difference(&before).cloned().collect();
            if let Some(files) = NEBTreeSet::try_from_set(added) {
                txn.check(Safeguard::Conflicted { files });
            }
            if workspace.snapshot(pathspecs)? != tree {
                Err(format!("files changed while committing to {change_id}; commit again"))?;
            }
            branch.tip = committed.tip;
            Ok(branch.tip)
        })
    }

    /// Drop what `change_id`'s workspace has on disk at the paths `pathspecs` match, all when
    /// empty, putting them back as the change's tip has them.
    pub fn discard(&self, change_id: &ChangeIdRef, pathspecs: &[Pathspec]) -> Result<()> {
        let workspace_id = self.workspace_of(change_id)?;
        let branches = [BranchOp::Update(change_id)];
        let workspaces = [WorkspaceOp::Update { id: workspace_id.to_ref() }];
        self.store.transact(&BTreeSet::new(), &[], &branches, &workspaces, |_txn, [], [_branch], [workspace]| {
            // The workspace was found before its lock was taken, so it may have switched since.
            if workspace.change().is_none_or(|held| **held != *change_id) {
                Err(format!("{change_id} is no longer checked out in workspace {workspace_id}"))?;
            }
            workspace.discard(pathspecs)
        })
    }

    /// Merge `change_id` into its one parent and archive it unless it is permanent, returning the
    /// parent. Conflicts landing in a root are errors, since a root is never searched for them:
    /// rebase and resolve them first. Safeguards not in `allow` refuse, checked last so that
    /// allowing them cannot run into an error. A change with a forge change is merged by the forge
    /// instead, once the same has been weighed; see [`Self::land_through_forge`]. The change's
    /// open children then have their parents fixed, which keeps their bases since it landed;
    /// children this repository has yet to see are left to fix their own.
    pub fn land(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<ChangeId> {
        let parent = match self.forge_merge(change_id, allow)? {
            Some(merge) => self.land_through_forge(&merge)?,
            None => self.land_recording(change_id, allow, true)?,
        };
        for child in self.children(change_id)? {
            self.fix_parents(&child, &BTreeSet::new())?;
        }
        Ok(parent)
    }

    /// What [`Self::land`] would return, refuse or fail with, landing nothing.
    pub fn land_dry_run(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<ChangeId> {
        self.land_recording(change_id, allow, false)
    }

    fn land_recording(
        &self,
        change_id: &ChangeIdRef,
        allow: &BTreeSet<SafeguardKind>,
        record: bool,
    ) -> Result<ChangeId> {
        let parent_id = self.store.query(|txn| landing_parent(txn, change_id))?;
        // The child's branch is declared so it cannot move between the merge and the archive.
        let branches = [BranchOp::Update(&parent_id), BranchOp::Update(change_id)];
        let logs = [change_id, &parent_id];
        self.store.transact(allow, &logs, &branches, &[], |txn, [child, parent_log], [parent, child_branch], []| {
            if child.archived {
                Err(format!("{change_id} is archived"))?;
            }
            let parents = &child.parents;
            let before = parent.tip;
            let landed = parent.land(child_branch, land_message(change_id, child))?;
            let conflicts: BTreeSet<RepoPath> =
                child_branch.conflicted_files(parents)?.into_iter().chain(landed).collect();
            let parent_metadata = txn.metadata(&parent_id)?;
            if !conflicts.is_empty() && parent_metadata.is_root() {
                Err(format!("{change_id} would land conflicts in {parent_id}, a root; rebase and resolve first"))?;
            }

            txn.check_owner(change_id)?;
            txn.check_parents_fixed(child)?;
            if let Some(reviewers) = NEBTreeSet::try_from_set(unreviewed(child, child_branch)?) {
                txn.check(Safeguard::Unreviewed { reviewers });
            }
            let broken = child_branch.asked(child)?.broken;
            if let Some(files) = NEBTreeSet::try_from_set(broken.into_keys().collect()) {
                txn.check(Safeguard::BrokenObligations { files });
            }
            if let Some(owners) = NEBTreeSet::try_from_set(child.unendorsed()) {
                txn.check(Safeguard::Unendorsed { owners });
            }
            // A root has no diff of its own to review.
            if !parent_metadata.is_root()
                && let Some(reviewers) = NEBTreeSet::try_from_set(unreviewed(parent_metadata, txn.branch(&parent_id)?)?)
            {
                txn.check(Safeguard::ParentUnreviewed { parent: parent_id.clone(), reviewers });
            }
            if let Some(files) = NEBTreeSet::try_from_set(conflicts) {
                txn.check(Safeguard::Conflicted { files });
            }
            if let Some(workspace) = child_branch.workspace()?
                && txn.workspace(workspace.to_ref())?.status()? != Status::Clean
            {
                txn.check(Safeguard::Uncommitted { workspace });
            }
            if !record {
                // Back where it was, so the transaction has nothing to write.
                parent.tip = before;
                return Ok(parent_id.clone());
            }
            // A root has no review to carry into.
            if !parent_metadata.is_root() {
                carry_review(child, child_branch, parent_log, txn.branch(&parent_id)?, parent)?;
            }
            let bases = child_branch.bases(child)?;
            child.landed = Some(Landed { revision: child_branch.tip, bases, commit: parent.tip });
            if !child.permanent {
                child.archived = true;
            }
            Ok(parent_id.clone())
        })
    }

    /// Bring `change_id` up to date with `onto`, or with every parent when `onto` is `None`.
    /// Cabaret never rewrites history, so each parent's tip is merged in; a conflicting merge is
    /// committed with markers and stops the rebase there, so those are resolved before the next.
    /// Safeguards not in `allow` refuse, before anything is merged.
    pub fn rebase(
        &self,
        change_id: &ChangeIdRef,
        onto: Option<&ChangeIdRef>,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<Rebase> {
        self.store.transact(allow, &[], &[BranchOp::Update(change_id)], &[], |txn, [], [branch], []| {
            let metadata = txn.metadata(change_id)?;
            let targets = rebase_targets(metadata, onto)?;
            txn.check_owner(change_id)?;
            txn.check_parents_fixed(metadata)?;
            if let Some(files) = NEBTreeSet::try_from_set(branch.conflicted_files(&metadata.parents)?) {
                txn.check(Safeguard::Conflicted { files });
            }
            for target in &targets {
                let parent = txn.branch(target)?;
                // A parent already merged in brings nothing, conflicts included.
                if txn.is_predecessor(parent.tip, branch.tip)? {
                    continue;
                }
                if let Some(files) = NEBTreeSet::try_from_set(parent.conflicted_files(&txn.metadata(target)?.parents)?)
                {
                    txn.check(Safeguard::ParentConflicted { parent: target.clone(), files });
                }
            }

            let mut rebase = Rebase { merged: BTreeSet::new(), conflicts: BTreeSet::new(), remaining: BTreeSet::new() };
            let mut targets = targets.into_iter();
            for parent_id in targets.by_ref() {
                if let Some(conflicts) = branch.merge(txn.branch(&parent_id)?, "rebase")? {
                    rebase.merged.insert(parent_id);
                    rebase.conflicts = conflicts;
                    if !rebase.conflicts.is_empty() {
                        break;
                    }
                }
            }
            rebase.remaining = targets.collect();
            Ok(rebase)
        })
    }

    pub fn archive(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            if metadata.archived {
                return Ok(());
            }
            if let Some(children) = NEBTreeSet::try_from_set(open_children(txn, change_id)?) {
                txn.check(Safeguard::OpenChildren { children });
            }
            if metadata.permanent {
                txn.check(Safeguard::Permanent);
            }
            metadata.archived = true;
            Ok(())
        })
    }

    pub fn unarchive(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            if !metadata.archived {
                return Ok(());
            }
            metadata.archived = false;
            txn.check_parents_fixed(metadata)
        })
    }

    pub fn add_owner(&self, change_id: &ChangeIdRef, owner: &Identity) -> Result<()> {
        self.store.update_metadata(&BTreeSet::new(), change_id, |_txn, metadata| {
            metadata.owners.insert(owner.clone());
            Ok(())
        })
    }

    pub fn remove_owner(
        &self,
        change_id: &ChangeIdRef,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            if !metadata.owners.remove(owner) {
                return Ok(());
            }
            if *owner != txn.identity()? {
                txn.check(Safeguard::RemovesOthers { owners: nebts![owner.clone()] });
            }
            if metadata.owners.is_empty() {
                txn.check(Safeguard::Ownerless);
            }
            Ok(())
        })
    }

    pub fn set_owners(
        &self,
        change_id: &ChangeIdRef,
        owners: &BTreeSet<Identity>,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            if metadata.owners == *owners {
                return Ok(());
            }
            let you = txn.identity()?;
            let others = metadata.owners.difference(owners).filter(|owner| **owner != you).cloned().collect();
            if let Some(others) = NEBTreeSet::try_from_set(others) {
                txn.check(Safeguard::RemovesOthers { owners: others });
            }
            if owners.is_empty() {
                txn.check(Safeguard::Ownerless);
            }
            metadata.owners.clone_from(owners);
            Ok(())
        })
    }

    /// Declare `parent_id` a parent of `change_id`. A parent descending from the change is an
    /// error, since the graph would cycle.
    pub fn add_parent(
        &self,
        change_id: &ChangeIdRef,
        parent_id: &ChangeIdRef,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            if !metadata.parents.insert(parent_id.to_owned()) {
                return Ok(());
            }
            if parent_id == change_id {
                Err(format!("{change_id} cannot be its own parent"))?;
            }
            if txn.ancestors(parent_id)?.contains(change_id) {
                Err(format!("{parent_id} descends from {change_id}, so it cannot be its parent"))?;
            }
            txn.check_parents_fixed(metadata)?;
            let parents = NEBTreeSet::try_from_set(metadata.parents.clone()).expect("a parent was just added");
            let (first, rest) = parents.nonempty_iter().next();
            let mut common = txn.ancestors(first)?;
            for parent in rest {
                common = &common & &txn.ancestors(parent)?;
            }
            if common.is_empty() {
                txn.check(Safeguard::NoCommonAncestor { parents });
            }
            Ok(())
        })
    }

    pub fn remove_parent(
        &self,
        change_id: &ChangeIdRef,
        parent_id: &ChangeIdRef,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            let branch = txn.branch(change_id)?;
            let before = branch.base(metadata)?;
            if !metadata.parents.remove(parent_id) {
                return Ok(());
            }
            if branch.base(metadata)? != before {
                txn.check(Safeguard::BaseMoves { removed: nebts![parent_id.to_owned()] });
            }
            if metadata.is_root() {
                txn.check(Safeguard::Parentless);
            }
            Ok(())
        })
    }

    /// Replace `change_id`'s archived parents with their own and drop those already an ancestor
    /// of another, see `Metadata::fixed_parents`. A parent archived without landing takes the
    /// base back with it, which refuses unless allowed.
    pub fn fix_parents(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            let branch = txn.branch(change_id)?;
            let before = branch.base(metadata)?;
            let fixed = metadata.fixed_parents()?;
            let unfixed = std::mem::replace(&mut metadata.parents, fixed);
            if branch.base(metadata)? != before {
                let removed = NEBTreeSet::try_from_set(&unfixed - &metadata.parents)
                    .expect("fixing moves the base only by removing parents");
                txn.check(Safeguard::BaseMoves { removed });
            }
            Ok(())
        })
    }

    /// Record that this repository's identity has reviewed the files of `change_id` that
    /// `pathspecs` match up to `head`, by default the change's tip, returning them. Each pathspec
    /// matches among the files left to review and those marked before, since re-marking a reviewed
    /// file is harmless, and is refused if it matches none.
    pub fn mark(
        &self,
        change_id: &ChangeIdRef,
        pathspecs: &[Pathspec],
        head: Option<RevisionId>,
    ) -> Result<BTreeSet<RepoPath>> {
        self.store.update_metadata(&BTreeSet::new(), change_id, |txn, metadata| {
            let branch = txn.branch(change_id)?;
            let revision = head.unwrap_or(branch.tip);
            let you = txn.identity()?;
            let left: Vec<ChangedFile> =
                review_diffs(metadata, branch, &you, &[])?.into_iter().map(|diff| diff.file).collect();
            let review = metadata.review.entry(you).or_default();
            let mut files = BTreeSet::new();
            let mut unmatched = Vec::new();
            for pathspec in pathspecs {
                let mut search = pathspec_search(&txn.repo, std::slice::from_ref(pathspec))?;
                let mut included = |path: &RepoPath| search.is_included(path.as_bstr(), Some(false));
                let mut matched = BTreeSet::new();
                matched
                    .extend(left.iter().filter(|file| file.paths().any(&mut included)).map(|file| file.path().clone()));
                matched.extend(review.keys().filter(|path| included(path)).cloned());
                if matched.is_empty() {
                    unmatched.push(format!("'{}'", pathspec.0.path()));
                }
                files.append(&mut matched);
            }
            if !unmatched.is_empty() {
                Err(format!(
                    "nothing left to review or marked before in {change_id} matches {}",
                    unmatched.join(", ")
                ))?;
            }
            review.extend(files.iter().map(|file| (file.clone(), revision)));
            Ok(files)
        })
    }

    /// Record that this repository's identity approves `change_id` as a whole, which holds however
    /// the change evolves after, unlike review. Endorsing with files left to review is refused.
    /// An owner's endorsement puts a change up for review by its owners, if by no one before.
    pub fn endorse(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            let you = txn.identity()?;
            if !review_diffs(metadata, txn.branch(change_id)?, &you, &[])?.is_empty() {
                txn.check(Safeguard::Unreviewed { reviewers: NEBTreeSet::new(you.clone()) });
            }
            if metadata.endorsers.insert(you.clone()) {
                if metadata.reviewing == Reviewing::None && metadata.owners.contains(&you) {
                    metadata.reviewing = Reviewing::Owners;
                }
                open_to_all(metadata, txn.branch(change_id)?)?;
            }
            Ok(())
        })
    }

    pub fn unendorse(&self, change_id: &ChangeIdRef) -> Result<()> {
        self.store.update_metadata(&BTreeSet::new(), change_id, |txn, metadata| {
            metadata.endorsers.remove(&txn.identity()?);
            Ok(())
        })
    }

    pub fn set_title(&self, change_id: &ChangeIdRef, title: Option<String>) -> Result<()> {
        self.store.update_metadata(&BTreeSet::new(), change_id, |_txn, metadata| {
            metadata.title = title;
            Ok(())
        })
    }

    /// Set `change_id`'s description; `None` or an empty text clears it.
    /// Line endings are stored as `\n` whatever the platform wrote, so the same text is the same
    /// description everywhere it is compared.
    pub fn set_description(&self, change_id: &ChangeIdRef, description: Option<String>) -> Result<()> {
        let description = description.map(|text| text.replace("\r\n", "\n")).filter(|text| !text.is_empty());
        self.store.update_metadata(&BTreeSet::new(), change_id, |_txn, metadata| {
            metadata.description = description;
            Ok(())
        })
    }

    pub fn set_permanent(
        &self,
        change_id: &ChangeIdRef,
        permanent: bool,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            if metadata.permanent == permanent {
                return Ok(());
            }
            if metadata.archived {
                Err(format!("{change_id} is archived"))?;
            }
            txn.check_owner(change_id)?;
            if permanent {
                let mut impermanent = BTreeSet::new();
                for parent_id in &metadata.parents {
                    let parent = txn.metadata(parent_id)?;
                    // A root never lands, so is as permanent as a change gets.
                    if !parent.permanent && !parent.is_root() {
                        impermanent.insert(parent_id.clone());
                    }
                }
                if let Some(parents) = NEBTreeSet::try_from_set(impermanent) {
                    txn.check(Safeguard::ImpermanentParents { parents });
                }
            }
            metadata.permanent = permanent;
            Ok(())
        })
    }

    pub fn set_reviewing(
        &self,
        change_id: &ChangeIdRef,
        reviewing: Reviewing,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update_metadata(allow, change_id, |txn, metadata| {
            if metadata.reviewing == reviewing {
                return Ok(());
            }
            txn.check_owner(change_id)?;
            if reviewing == Reviewing::All {
                let minimum = txn.branch(change_id)?.config()?.minimum_owners.get();
                if metadata.owners.len() < minimum {
                    txn.check(Safeguard::FewOwners { owners: metadata.owners.len(), minimum });
                }
            }
            metadata.reviewing = reviewing;
            Ok(())
        })
    }

    /// Put the change up for review by the next wider audience: owners from no one, all from owners.
    pub fn widen_reviewing(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<Reviewing> {
        let reviewing = self
            .snapshot(change_id)?
            .reviewing
            .widened()
            .ok_or_else(|| format!("{change_id} is already up for review by all"))?;
        self.set_reviewing(change_id, reviewing, allow)?;
        Ok(reviewing)
    }
}

impl Cabaret {
    /// The changes `viewer` owns that are still open, since owners are to push those forward;
    /// those up for review with files `viewer` has left to review (see `review_diffs`), open or
    /// landed, since review left on a change stays due after its land, or open and left only for
    /// `viewer` to endorse as an owner, since its land waits on that too; and every change checked
    /// out in this device's workspaces, archived or not, since those are still active here; each
    /// with its ancestors as context. Also how long ago this device last synced, since every
    /// section is only as fresh as that.
    pub fn home(&self, viewer: &Identity) -> Result<Home> {
        let last_sync = match self.has_origin() {
            // Reloaded, since another instance may have synced since this one read config.
            true => Some(match cabaret_config::get::<SyncedAt>(&self.reloaded()?)? {
                // Clamped, as the clock may have moved back since.
                Some(SyncedAt(at)) => LastSync::Ago(Duration::from_secs(
                    u64::try_from(jiff::Timestamp::now().as_second() - at).unwrap_or(0),
                )),
                None => LastSync::Never,
            }),
            false => None,
        };
        self.store.query(|txn| {
            let trunk = txn.default_branch()?;
            let mut changes = BTreeMap::new();
            for id in txn.changes()? {
                changes.insert(id.clone(), txn.metadata(&id)?);
            }
            // TODO-someday(joel): a next step, the files left to review and a workspace's status are
            // each worked out afresh for every change on every render; keep them by the refs they
            // were read from.
            let mut owned = BTreeMap::new();
            let mut blocked = BTreeSet::new();
            for (id, metadata) in &changes {
                if !metadata.archived && metadata.owners.contains(viewer) {
                    let next_step = next_step(txn, id, viewer)?;
                    if next_step.as_ref().is_some_and(NextStep::blocked) {
                        blocked.insert(id.clone());
                    }
                    owned.insert(id.clone(), HomeDetail::Owned { next_step });
                }
            }
            // TODO-someday(joel): every landed change is searched for review left on every render,
            // which grows with the repository's history; the keeping above would bound it.
            let mut to_review = BTreeMap::new();
            for (id, metadata) in &changes {
                let branch = txn.branch(id)?;
                let reviewing = reviewing(metadata, branch);
                let asked = match metadata.owners.contains(viewer) {
                    true => reviewing != Reviewing::None,
                    false => reviewing == Reviewing::All,
                };
                if !asked {
                    continue;
                }
                // Review left on a change stays due after its land, unlike on one archived unlanded.
                if metadata.archived && metadata.landed_at(branch.tip).is_none() {
                    continue;
                }
                let detail = match NonZeroUsize::new(review_diffs(metadata, branch, viewer, &[])?.len()) {
                    Some(files) => HomeDetail::Review { files },
                    // A blocked tip is first its owners' to fix.
                    None if !metadata.archived
                        && metadata.owners.contains(viewer)
                        && !metadata.endorsers.contains(viewer)
                        && !blocked.contains(id) =>
                    {
                        HomeDetail::Endorse
                    }
                    None => continue,
                };
                to_review.insert(id.clone(), detail);
            }
            let checked_out = match self.audience {
                Audience::Elsewhere => None,
                Audience::Here => Some(checked_out(txn, &changes)?),
            };
            Ok(Home {
                viewer: viewer.clone(),
                last_sync,
                review: home_graph(&changes, to_review, &blocked, &trunk),
                owned: home_graph(&changes, owned, &blocked, &trunk),
                workspaces: checked_out.map(|checked_out| home_graph(&changes, checked_out, &blocked, &trunk)),
            })
        })
    }

    pub fn home_page(&self, viewer: &Identity) -> Result<Page> { Page::home(&self.home(viewer)?) }
}

/// What each of `changes` checked out in one of this device's workspaces is to be found as there.
fn checked_out<'txn, V>(
    txn: &'txn Transaction<'txn>,
    changes: &BTreeMap<ChangeId, V>,
) -> Result<BTreeMap<ChangeId, HomeDetail>> {
    let project = project_directory(&txn.repo)?;
    let mut checked_out = BTreeMap::new();
    for workspace in txn.workspaces()? {
        let workspace = txn.workspace(workspace.to_ref())?;
        if let Some(id) = workspace.change().filter(|id| changes.contains_key(*id)) {
            let (path, state) = match fs::canonicalize(workspace.path()) {
                Ok(path) if workspace.status()? == Status::Clean => (path, WorkspaceState::Clean),
                Ok(path) => (path, WorkspaceState::Uncommitted),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    (workspace.path().to_owned(), WorkspaceState::Missing)
                }
                Err(error) => return Err(error.into()),
            };
            let path = path.strip_prefix(&project).map(Path::to_owned).unwrap_or(path);
            checked_out.insert(id.clone(), HomeDetail::Workspace { path, state });
        }
    }
    Ok(checked_out)
}

/// Record origin's default branch as `origin/HEAD` and check it out as a local branch, as a
/// non-bare clone does; a bare clone leaves `HEAD` naming a branch it never made.
fn track_origin_head(repo: &gix::Repository) -> Result<()> {
    use gix::refs::{
        Target,
        transaction::{Change, LogChange, PreviousValue, RefEdit},
    };
    let Some(head) = repo.head_name()? else { return Ok(()) };
    let tracking: gix::refs::FullName = format!("refs/remotes/origin/{}", head.shorten()).try_into()?;
    let Some(mut tip) = repo.try_find_reference(&tracking)? else { return Ok(()) };
    repo.reference(head, tip.peel_to_id()?.detach(), PreviousValue::MustNotExist, "clone: from origin")?;
    repo.edit_reference(RefEdit {
        change: Change::Update {
            log: LogChange::default(),
            expected: PreviousValue::MustNotExist,
            new: Target::Symbolic(tracking),
        },
        name: "refs/remotes/origin/HEAD".try_into()?,
        deref: false,
    })?;
    Ok(())
}

/// `None` for a change that cannot land: an archived one, or a root.
fn next_step<'txn>(
    txn: &'txn Transaction<'txn>,
    change_id: &ChangeIdRef,
    viewer: &Identity,
) -> Result<Option<NextStep>> {
    let metadata = txn.metadata(change_id)?;
    if metadata.archived {
        return Ok(None);
    }
    let Some(parents) = NEBTreeSet::try_from_set(metadata.parents.clone()) else { return Ok(None) };

    // Fix broken states if present
    if metadata.fixed_parents()? != metadata.parents {
        return Ok(Some(NextStep::FixParents));
    }
    let branch = txn.branch(change_id)?;
    if let Some(files) = NEBTreeSet::try_from_set(branch.conflicted_files(parents.as_ref())?) {
        return Ok(Some(NextStep::ResolveConflicts { files }));
    }
    if let Some(broken) = NEBTreeMap::try_from_map(branch.asked(metadata)?.broken) {
        return Ok(Some(NextStep::FixObligations { broken }));
    }

    // Work towards landing
    if branch.changed_files(metadata, &[])?.is_empty() {
        return Ok(Some(NextStep::AddCode));
    }
    let mut unreviewed = unreviewed(metadata, branch)?;
    if metadata.reviewing == Reviewing::Owners
        && unreviewed.is_disjoint(&metadata.owners)
        && metadata.unendorsed().is_empty()
        && metadata.owners.len() < branch.config()?.minimum_owners.get()
    {
        return Ok(Some(NextStep::AddOwners));
    }
    let awaited = !unreviewed.is_empty();
    match metadata.reviewing {
        Reviewing::None => unreviewed.clear(),
        Reviewing::Owners => unreviewed.retain(|reviewer| metadata.owners.contains(reviewer)),
        Reviewing::All => {}
    }
    // Parents keep moving, so catching up with them waits behind what `viewer` has to do
    // themselves, but goes ahead of waiting on others, who are then spared reviewing twice.
    let catch_up = || catching_up(txn, &parents, branch);
    let unendorsed = NEBTreeSet::try_from_set(metadata.unendorsed());
    let yours = unendorsed.clone().filter(|owners| owners.contains(viewer));
    match (NEBTreeSet::try_from_set(unreviewed), yours) {
        (Some(reviewers), _) if reviewers.contains(viewer) => return Ok(Some(NextStep::Review { reviewers })),
        // Having read every file, `viewer` need not wait on other reviewers to endorse.
        (Some(_), Some(owners)) => return Ok(Some(NextStep::Endorse { owners })),
        (Some(reviewers), None) => return Ok(Some(catch_up()?.unwrap_or(NextStep::Review { reviewers }))),
        (None, _) if awaited => return Ok(Some(NextStep::RequestReview)),
        (None, _) => {}
    }
    match unendorsed {
        Some(owners) if owners.contains(viewer) => return Ok(Some(NextStep::Endorse { owners })),
        Some(owners) => return Ok(Some(catch_up()?.unwrap_or(NextStep::Endorse { owners }))),
        None => {}
    }
    if let Some(step) = catch_up()? {
        return Ok(Some(step));
    }
    Ok(Some(match parents.iter().collect::<Vec<_>>().as_slice() {
        [into] => NextStep::Land { into: (*into).clone() },
        _ => NextStep::LandParents { parents },
    }))
}

fn behind<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
    let metadata = txn.metadata(change_id)?;
    if metadata.archived {
        return Ok(BTreeSet::new());
    }
    stale(txn, &metadata.parents, txn.branch(change_id)?)
}

/// Those of `parents` whose tip `branch` has yet to take in.
fn stale<'txn>(
    txn: &'txn Transaction<'txn>,
    parents: &BTreeSet<ChangeId>,
    branch: &Branch<'txn>,
) -> Result<BTreeSet<ChangeId>> {
    let mut stale = BTreeSet::new();
    for parent in parents {
        if !txn.is_predecessor(txn.branch(parent)?.tip, branch.tip)? {
            stale.insert(parent.clone());
        }
    }
    Ok(stale)
}

/// The step that brings a change up to date with `parents` that have moved on, if any have.
fn catching_up<'txn>(
    txn: &'txn Transaction<'txn>,
    parents: &NEBTreeSet<ChangeId>,
    branch: &Branch<'txn>,
) -> Result<Option<NextStep>> {
    let stale = stale(txn, parents.as_ref(), branch)?;
    let mut conflicted = BTreeSet::new();
    for parent in &stale {
        if !txn.branch(parent)?.conflicted_files(&txn.metadata(parent)?.parents)?.is_empty() {
            conflicted.insert(parent.clone());
        }
    }
    Ok(NEBTreeSet::try_from_set(conflicted)
        .map(|parents| NextStep::ResolveParentConflicts { parents })
        .or_else(|| NEBTreeSet::try_from_set(stale).map(|parents| NextStep::Rebase { parents })))
}

/// Put a change up for review by all once its owners are done with it: each has reviewed every
/// file and endorsed, and they are as many as the repository asks. Only from review by owners:
/// a change up for review by no one waits for an owner to endorse it. Asked only as an
/// endorsement is made, so review never widens while nobody is acting on it.
fn open_to_all(metadata: &mut Metadata<'_>, branch: &Branch<'_>) -> Result<()> {
    if metadata.reviewing != Reviewing::Owners
        || !metadata.unendorsed().is_empty()
        || metadata.owners.len() < branch.config()?.minimum_owners.get()
    {
        return Ok(());
    }
    for owner in metadata.owners.iter().filter(|owner| !owner.is_forge_account()) {
        if !branch.review_files(metadata, metadata.reviewed(owner), &[])?.is_empty() {
            return Ok(());
        }
    }
    metadata.reviewing = Reviewing::All;
    Ok(())
}

/// Who a change is up for review by. A landed one is past being held back from anyone, so
/// whoever it asks has their review of it left, whatever stage it landed at.
fn reviewing(metadata: &Metadata<'_>, branch: &Branch<'_>) -> Reviewing {
    match metadata.landed_at(branch.tip) {
        Some(_) => Reviewing::All,
        None => metadata.reviewing,
    }
}

/// The files `reviewer` has left to review of a change, restricted to `pathspecs` (all when
/// empty); see `Branch::review_diffs`. An owner reviews every file. Anyone else reviews the files
/// that obligations ask them for, and only once the change is up for review by all; broken
/// obligations ask nobody, being the owners' to fix first.
fn review_diffs(
    metadata: &Metadata<'_>,
    branch: &Branch<'_>,
    reviewer: &Identity,
    pathspecs: &[Pathspec],
) -> Result<Vec<FileDiff>> {
    let mut diffs = branch.review_diffs(metadata, metadata.reviewed(reviewer), pathspecs)?;
    if metadata.owners.contains(reviewer) {
        return Ok(diffs);
    }
    if reviewing(metadata, branch) != Reviewing::All {
        return Ok(Vec::new());
    }
    let asked = branch.asked(metadata)?;
    // A broken change is its owners' to fix before anyone else reads it.
    if !asked.broken.is_empty() {
        return Ok(Vec::new());
    }
    let asked: BTreeSet<&RepoPath> =
        [&asked.block, &asked.follow].into_iter().filter_map(|asked| asked.get(reviewer)).flatten().collect();
    diffs.retain(|diff| asked.contains(diff.file.path()));
    Ok(diffs)
}

/// Those a land waits for the review of: owners with files left, since owners are to review every
/// file of their changes, and whoever a blocking obligation still asks; broken obligations ask
/// nobody, and are refused on their own. A forge account is not among them: a forge approves a
/// change whole, which is its endorsing, and marks no files.
fn unreviewed(metadata: &Metadata<'_>, branch: &Branch<'_>) -> Result<BTreeSet<Identity>> {
    let mut reviewers = BTreeSet::new();
    for owner in metadata.owners.iter().filter(|owner| !owner.is_forge_account()) {
        if !branch.review_files(metadata, metadata.reviewed(owner), &[])?.is_empty() {
            reviewers.insert(owner.clone());
        }
    }
    reviewers.extend(branch.asked(metadata)?.block.into_keys());
    Ok(reviewers)
}

/// The files each reviewer of a change has left to review. Its reviewers are its owners, who
/// review every file, and whoever else obligations ask or has marked files, who reviews what
/// obligations still ask them for. A forge account marks no files, so is not among them.
fn left_to_review(metadata: &Metadata<'_>, branch: &Branch<'_>) -> Result<BTreeMap<Identity, BTreeSet<RepoPath>>> {
    let mut left: BTreeMap<Identity, BTreeSet<RepoPath>> =
        metadata.review.keys().map(|reviewer| (reviewer.clone(), BTreeSet::new())).collect();
    let asked = branch.asked(metadata)?;
    for (reviewer, files) in asked.block.into_iter().chain(asked.follow) {
        left.entry(reviewer).or_default().extend(files);
    }
    for owner in &metadata.owners {
        let files = branch.review_files(metadata, metadata.reviewed(owner), &[])?;
        left.insert(owner.clone(), files.iter().map(|file| file.path().clone()).collect());
    }
    left.retain(|reviewer, _| !reviewer.is_forge_account());
    Ok(left)
}

/// Carry review across the land of `child` into `parent`, whose branch the land moved from
/// `before` to `landed`, so that nobody reads the child's work twice. It is carried for whoever
/// reviews either change, by what they had left of each before the land, one who does not review a
/// change having nothing left of it:
///
/// - Nothing left of the child, or nothing left of the parent: what the land brought them to review in the parent is
///   marked reviewed at the landed tip. Files they already had left of the parent stay left, and with them what the
///   child did to those files.
/// - Something left of both: what they had left of the child is marked reviewed at its tip, since they will read it as
///   part of the parent.
pub fn carry_review<'txn>(
    child: &mut Metadata<'txn>,
    child_branch: &Branch<'txn>,
    parent: &mut Metadata<'txn>,
    before: &Branch<'txn>,
    landed: &Branch<'txn>,
) -> Result<()> {
    let left_of_child = left_to_review(child, child_branch)?;
    let left_before = left_to_review(parent, before)?;
    let left_landed = left_to_review(parent, landed)?;
    let none = BTreeSet::new();
    let reviewers: BTreeSet<&Identity> =
        left_of_child.keys().chain(left_before.keys()).chain(left_landed.keys()).collect();
    for reviewer in reviewers {
        let [left_of_child, left_before, left_landed] =
            [&left_of_child, &left_before, &left_landed].map(|left| left.get(reviewer).unwrap_or(&none));
        let (metadata, files, revision) = match left_of_child.is_empty() || left_before.is_empty() {
            true => (&mut *parent, left_landed - left_before, landed.tip),
            false => (&mut *child, left_of_child.clone(), child_branch.tip),
        };
        if !files.is_empty() {
            metadata.review.entry(reviewer.clone()).or_default().extend(files.into_iter().map(|file| (file, revision)));
        }
    }
    Ok(())
}

/// The open changes landing into `change_id`.
fn open_children<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
    let mut children = BTreeSet::new();
    for id in txn.changes()? {
        let metadata = txn.metadata(&id)?;
        if !metadata.archived && metadata.parents.contains(change_id) {
            children.insert(id);
        }
    }
    Ok(children)
}

/// `change_id`'s metadata as the land that `commit` made left it, and its branch at the tip that
/// landed.
fn at_land<'txn>(
    txn: &'txn Transaction<'txn>,
    change_id: &ChangeIdRef,
    commit: RevisionId,
) -> Result<(Metadata<'txn>, Branch<'txn>)> {
    let metadata = txn.metadata(change_id)?.at_land(commit)?;
    let tip = metadata.landed.as_ref().expect("read as a land left it").revision;
    Ok((metadata, Branch::new(txn, change_id.to_owned(), tip)))
}

/// The files `branch` changes from its base to its tip, restricted to `pathspecs` (all when
/// empty), with the revisions holding both sides of each.
fn diffs(metadata: &Metadata<'_>, branch: &Branch<'_>, pathspecs: &[Pathspec]) -> Result<Vec<FileDiff>> {
    let base = branch.base(metadata)?;
    let files = branch.changed_files(metadata, pathspecs)?;
    Ok(files.into_iter().map(|file| FileDiff::new(file, base, branch.tip)).collect())
}

/// The one parent `change_id` lands into.
fn landing_parent<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<ChangeId> {
    match txn.metadata(change_id)?.parents.iter().collect::<Vec<_>>().as_slice() {
        [] => Err(format!("{change_id} cannot land while it has no parents"))?,
        [_, _, ..] => Err(format!("{change_id} cannot land while it has multiple parents"))?,
        [parent] => Ok((*parent).clone()),
    }
}

/// The message of the commit that lands `change_id`: its title, its description, and its id as a
/// trailer, so that the parent's history names each change landed in it.
pub fn land_message(change_id: &ChangeIdRef, metadata: &Metadata<'_>) -> String {
    let title = metadata.title.clone().unwrap_or_else(|| change_id.to_string());
    let description = metadata.description.iter().map(|description| format!("{}\n\n", description.trim_end()));
    format!("{title}\n\n{}Change: {change_id}\n", description.collect::<String>())
}

/// The parents rebasing onto `onto`, or onto every parent when `None`, merges in.
fn rebase_targets(metadata: &Metadata<'_>, onto: Option<&ChangeIdRef>) -> Result<BTreeSet<ChangeId>> {
    let change_id = metadata.id();
    let parents = &metadata.parents;
    Ok(match onto {
        None if parents.is_empty() => Err(format!("{change_id} has no parents to rebase onto"))?,
        None => parents.clone(),
        Some(onto) if parents.contains(onto) => BTreeSet::from([onto.to_owned()]),
        Some(onto) => Err(format!("{onto} is not a parent of {change_id}"))?,
    })
}

/// The directory the repository's workspaces are laid out in: the one holding the main workspace,
/// or a bare repository's own.
fn project_directory(repo: &gix::Repository) -> Result<PathBuf> {
    let main = repo.main_repo()?;
    let inside = fs::canonicalize(main.workdir().unwrap_or(main.git_dir()))?;
    Ok(inside.parent().ok_or("the repository has no parent directory")?.to_owned())
}

/// `selected`, each with what its section says of it, and their ancestors within `changes`; an
/// archived change hangs off what it landed into. Trunk is drawn only when selected: as mere
/// context it would root every stack, saying nothing. Those in `blocked` are drawn as such.
fn home_graph(
    changes: &BTreeMap<ChangeId, &Metadata<'_>>,
    mut selected: BTreeMap<ChangeId, HomeDetail>,
    blocked: &BTreeSet<ChangeId>,
    trunk: &ChangeId,
) -> HomeGraph {
    let trunk_drawn = selected.contains_key(trunk);
    let drawn = |id: &ChangeId| changes.contains_key(id) && (id != trunk || trunk_drawn);
    let mut nodes = BTreeMap::new();
    let mut frontier: VecDeque<ChangeId> = selected.keys().cloned().collect();
    while let Some(id) = frontier.pop_front() {
        if nodes.contains_key(&id) {
            continue;
        }
        let metadata = changes[&id];
        let parents: BTreeSet<ChangeId> = metadata.parents.iter().filter(|id| drawn(id)).cloned().collect();
        frontier.extend(parents.iter().cloned());
        let node = HomeNode {
            title: metadata.title.clone(),
            detail: selected.remove(&id),
            archived: metadata.archived,
            blocked: blocked.contains(&id),
            parents,
        };
        nodes.insert(id, node);
    }
    HomeGraph { nodes }
}
