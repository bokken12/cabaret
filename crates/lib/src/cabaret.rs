use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::Duration,
};

use cabaret_config::{Hints, Prefix, SyncedAt};
use cabaret_page::{
    CheckedOut, DiffView, Home, HomeDetail, HomeGraph, HomeNode, HomeStatus, LastSync, NextStep, Page, Route,
    TabCounts, WorkspaceState,
};
use cabaret_transaction::{Change, ChangeOp, Landed, Queue, Status, Store, Transaction, pathspec_search};
use cabaret_types::{
    Actor, ChangeAt, ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, FileDiff, FileVersion, Hunks, Identity,
    Landing, LineCounts, Pathspec, RepoPath, Result, Reviewing, RevisionId, Todo, TodoKind, ViewDiff, reading_order,
    safeguard::{Safeguard, SafeguardKind},
};
use jiff::ZonedDateTime;
use nonempty_collections::{NEBTreeMap, NEBTreeSet, NonEmptyIterator, nebts};

/// Marks a project directory, one holding the bare repository `.bare` beside one workspace per
/// change, as the repository's own: git commands work from it and nothing else shares it.
const GITFILE: &str = "gitdir: ./.bare\n";

/// Beyond this many files a view skips reading them, to count their lines or to order them by what
/// they mention, so that a huge change lists quickly.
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
                if let Some(title) = &txn.change(&change)?.title {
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

    pub fn title<'a>(&self, at: impl Into<ChangeAt<'a>>) -> Result<Option<String>> {
        let at = at.into();
        self.store.query(|txn| Ok(viewed(txn, at)?.title.clone()))
    }

    pub fn snapshot<'a>(&self, at: impl Into<ChangeAt<'a>>) -> Result<ChangeSnapshot> {
        let at = at.into();
        self.store.query(|txn| snapshot(txn, at))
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
        self.store.query(|txn| sides(txn, diff))
    }

    pub fn base(&self, change_id: &ChangeIdRef) -> Result<RevisionId> {
        self.store.query(|txn| txn.change(change_id)?.base())
    }

    pub fn changed_files<'a>(&self, at: impl Into<ChangeAt<'a>>, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        let at = at.into();
        self.store.query(|txn| viewed(txn, at)?.changed_files(pathspecs))
    }

    /// The page `route` names, as this repository's identity sees it. A change's pages carry its
    /// tabs under their heading, which names the change the tabs are of.
    pub fn page(&self, route: &Route) -> Result<Page> {
        let (at, view) = match route {
            Route::Home { section } => return Page::home_section(&self.home(&self.identity()?)?, *section),
            Route::Show { change, land } => (ChangeAt { change, land: *land }, None),
            Route::Files { view, change, land } => (ChangeAt { change, land: *land }, Some(*view)),
        };
        self.store.query(|txn| {
            let mut page = match view {
                None => show_page(txn, self.audience, at)?,
                Some(view) => files_page(txn, self.audience, at, view, &[])?,
            };
            page.insert(1, change_tabs(txn, self.audience, at, view)?);
            Ok(page)
        })
    }

    /// The change's page as it now is, or as a land left it, which nothing changes; either way
    /// over the changes landed in it.
    pub fn show_page<'a>(&self, at: impl Into<ChangeAt<'a>>) -> Result<Page> {
        let at = at.into();
<<<<<<< flat-change
        let change_id = at.change;
        let hints = self.config::<Hints>()?.unwrap_or_default();
        self.store.query(|txn| {
            let change = snapshot(txn, at)?;
            let mut page = match at.land {
                Some(_) => Page::land(change_id, &change),
                None => {
                    let workspace = match (self.audience, &change.workspace) {
                        (Audience::Elsewhere, _) => CheckedOut::Hidden,
                        (Audience::Here, Some(workspace)) => CheckedOut::In(txn.workspace(workspace.to_ref())?.path()),
                        (Audience::Here, None) => CheckedOut::Nowhere,
                    };
                    Page::show(
                        change_id,
                        &change,
                        workspace,
                        next_step(txn, change_id, &txn.identity()?)?.as_ref(),
                        &txn.identity()?,
                        hints,
                        &behind(txn, change_id)?,
                    )
                }
            };
            page.append(Page::landed(&viewed(txn, at)?.lands()?));
            Ok(page)
        })
||||||| base
        let change_id = at.change;
        let hints = self.config::<Hints>()?.unwrap_or_default();
        self.store.query(|txn| {
            let change = snapshot(txn, at)?;
            let mut page = match at.land {
                Some(_) => Page::land(change_id, &change),
                None => {
                    let workspace = match (self.audience, &change.workspace) {
                        (Audience::Elsewhere, _) => CheckedOut::Hidden,
                        (Audience::Here, Some(workspace)) => CheckedOut::In(txn.workspace(workspace.to_ref())?.path()),
                        (Audience::Here, None) => CheckedOut::Nowhere,
                    };
                    Page::show(
                        change_id,
                        &change,
                        workspace,
                        next_step(txn, change_id, &txn.identity()?)?.as_ref(),
                        &txn.identity()?,
                        hints,
                        &behind(txn, change_id)?,
                    )
                }
            };
            let (metadata, branch) = viewed(txn, at)?;
            page.append(Page::landed(&branch.landed(&metadata)?));
            Ok(page)
        })
=======
        self.store.query(|txn| show_page(txn, self.audience, at))
>>>>>>> forge-change
    }

    /// The files of `at` this repository's identity has left to review, restricted to
    /// `pathspecs` (all when empty); see [`review_diffs`].
    pub fn review_files<'a>(&self, at: impl Into<ChangeAt<'a>>, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        let at = at.into();
        self.store.query(|txn| {
            let diffs = review_diffs(&*viewed(txn, at)?, &txn.identity()?, pathspecs)?;
            Ok(diffs.into_iter().map(|diff| diff.file).collect())
        })
    }

    /// The files the workspace holding `change_id` has on disk that differ from the change's tip,
    /// restricted to `pathspecs` (all when empty): what [`Self::commit`] would record.
    pub fn workspace_files(&self, change_id: &ChangeIdRef, pathspecs: &[Pathspec]) -> Result<Vec<ChangedFile>> {
        self.store.query(|txn| txn.branch(change_id)?.checked_out()?.changed_files(pathspecs))
    }

    /// The files `at`'s `view` diffs, restricted to `pathspecs` (all when empty).
    pub fn view_files<'a>(
        &self,
        at: impl Into<ChangeAt<'a>>,
        view: DiffView,
        pathspecs: &[Pathspec],
    ) -> Result<Vec<ChangedFile>> {
        Ok(self.view_diff(at, view, pathspecs)?.files.into_iter().map(|diff| diff.file).collect())
    }

    pub fn files_page<'a>(&self, at: impl Into<ChangeAt<'a>>, view: DiffView, pathspecs: &[Pathspec]) -> Result<Page> {
        let at = at.into();
        self.store.query(|txn| files_page(txn, self.audience, at, view, pathspecs))
    }

    /// The diffs of the files `at`'s `view` diffs, restricted to `pathspecs` (all when
    /// empty), under the change's tabs; see [`Page::diff`].
    // TODO-someday(joel): a huge diff makes a huge page; cut it short as `COUNTED_FILES` does counting.
    pub fn diff_page<'a>(&self, at: impl Into<ChangeAt<'a>>, view: DiffView, pathspecs: &[Pathspec]) -> Result<Page> {
        let at = at.into();
        self.store.query(|txn| {
            let files = view_diff(txn, self.audience, at, view, pathspecs)?
                .files
                .into_iter()
                .map(|diff| {
                    let (before, after) = sides(txn, &diff)?;
                    Ok((diff.file, Hunks::new(before.as_ref(), after.as_ref())))
                })
                .collect::<Result<Vec<_>>>()?;
            let (metadata, _) = viewed(txn, at)?;
            let mut page = Page::diff(at, metadata.title.as_deref(), view, &files);
            page.insert(1, change_tabs(txn, self.audience, at, Some(view))?);
            Ok(page)
        })
    }

    /// The files `at`'s `view` diffs, restricted to `pathspecs` (all when empty), with the
    /// revisions holding both sides of each, all read at once. The workspace view's after side is
    /// what the workspace has saved, as a commit on the tip that no branch holds, so that it stays
    /// as it was read.
    pub fn view_diff<'a>(
        &self,
        at: impl Into<ChangeAt<'a>>,
        view: DiffView,
        pathspecs: &[Pathspec],
    ) -> Result<ViewDiff> {
        let at = at.into();
<<<<<<< flat-change
        let change_id = at.change;
        let workspace_id = match view {
            DiffView::Workspace if self.audience == Audience::Elsewhere => Err("workspaces are not shown here")?,
            DiffView::Workspace => Some(self.workspace_of(unlanded(at)?)?),
            DiffView::Diff | DiffView::Review => None,
        };
        self.store.query(|txn| {
            let change = viewed(txn, at)?;
            let tip = change.tip;
            let files = match view {
                DiffView::Diff => diffs(&change, pathspecs)?,
                DiffView::Review => review_diffs(&change, &txn.identity()?, pathspecs)?,
                DiffView::Workspace => {
                    let workspace = txn.workspace(workspace_id.as_ref().expect("looked up above").to_ref())?;
                    // One read of the disk, so every file listed is in the saved commit.
                    let tree = workspace.saved_tree(pathspecs)?;
                    let saved = txn.commit(tree, vec![tip], change_id.as_bstr())?;
                    workspace.saved_changes(tree)?.into_iter().map(|file| FileDiff::new(file, tip, saved)).collect()
                }
            };
            Ok(ViewDiff { tip, files: in_reading_order(txn, files)? })
        })
||||||| base
        let change_id = at.change;
        let workspace_id = match view {
            DiffView::Workspace if self.audience == Audience::Elsewhere => Err("workspaces are not shown here")?,
            DiffView::Workspace => Some(self.workspace_of(unlanded(at)?)?),
            DiffView::Diff | DiffView::Review => None,
        };
        self.store.query(|txn| {
            let (metadata, branch) = viewed(txn, at)?;
            let tip = branch.tip;
            let files = match view {
                DiffView::Diff => diffs(&metadata, &branch, pathspecs)?,
                DiffView::Review => review_diffs(&metadata, &branch, &txn.identity()?, pathspecs)?,
                DiffView::Workspace => {
                    let workspace = txn.workspace(workspace_id.as_ref().expect("looked up above").to_ref())?;
                    // One read of the disk, so every file listed is in the saved commit.
                    let tree = workspace.saved_tree(pathspecs)?;
                    let saved = txn.commit(tree, vec![tip], change_id.as_bstr())?;
                    workspace.saved_changes(tree)?.into_iter().map(|file| FileDiff::new(file, tip, saved)).collect()
                }
            };
            Ok(ViewDiff { tip, files: in_reading_order(txn, files)? })
        })
=======
        self.store.query(|txn| view_diff(txn, self.audience, at, view, pathspecs))
>>>>>>> forge-change
    }

    /// The `TODO`s of every kind on the lines `change_id` adds from its base to its tip, in file
    /// then line order. They are searched for anew each time, so there is nothing kept to fall
    /// out of date.
    pub fn added_todos(&self, change_id: &ChangeIdRef) -> Result<Vec<Todo>> {
        self.store.query(|txn| added_todos(txn, txn.change(change_id)?))
    }

    /// The `TODO`s of every kind anywhere in the files `change_id` has at its tip, searched for
    /// anew as [`Self::added_todos`] are.
    pub fn tree_todos(&self, change_id: &ChangeIdRef) -> Result<Vec<Todo>> {
        self.store.query(|txn| {
            let mut todos = Vec::new();
            txn.each_file(txn.tip(change_id)?, |path, file| {
                todos.extend(Todo::added(&path, None, Some(&file)));
                Ok(())
            })?;
            Ok(todos)
        })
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
        let tip = self.store.query(|txn| txn.tip(first))?;
        let insert = ChangeOp::Insert { id: &change_id, tip };
        self.store.transact(allow, &[insert], |txn, [change]| {
            for parent_id in rest {
                change.merge(parent_id, txn.tip(parent_id)?, "create")?;
            }
            change.title = Some(name.to_owned());
            change.parents = parent_ids.iter().cloned().collect();
            change.owners = BTreeSet::from([owner.clone()]);
            txn.check_parents_fixed(change)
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
        // TODO-someday(joel): currently non-atomic to build tip
        let parents = self.store.query(|txn| Ok(txn.change(child_id)?.parents.clone()))?;
        let mut to_merge = parents.iter();
        let first = to_merge.next().ok_or_else(|| format!("{child_id} has no base to create a parent from"))?;

        let tip = self.store.query(|txn| txn.tip(first))?;
        let ops = [ChangeOp::Insert { id: &change_id, tip }, ChangeOp::Update(child_id)];
        self.store.transact(allow, &ops, |txn, [change, child]| {
            for parent_id in to_merge {
                change.merge(parent_id, txn.tip(parent_id)?, "create")?;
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
        self.store.update(allow, change_id, |txn, change| {
            let workspace = change.checked_out()?;
            if change.archived {
                Err(format!("{change_id} is archived"))?;
            }
            workspace.check_settled()?;
            let tree = workspace.saved_tree(pathspecs)?;
            if tree.0 == txn.repo.find_commit(change.tip)?.tree_id()?.detach() {
                Err(format!("{change_id} has nothing to commit"))?;
            }
            let before = change.conflicted_files()?;
            // The tip is made from the workspace's files, so they stay as they are: only the index moves.
            change.tip = txn.commit(tree, vec![change.tip], change_id.as_bstr())?;
            let added = change.conflicted_files()?.difference(&before).cloned().collect();
            if let Some(files) = NEBTreeSet::try_from_set(added) {
                txn.check(Safeguard::Conflicted { files });
            }
            let (workspace_id, pathspecs) = (workspace.id().into_owned(), pathspecs.to_vec());
            txn.defer(move |txn| txn.workspace(workspace_id.to_ref())?.snapshot(&pathspecs));
            Ok(change.tip)
        })
    }

    /// Drop what `change_id`'s workspace has on disk at the paths `pathspecs` match, all when
    /// empty, putting them back as the change's tip has them.
    pub fn discard(&self, change_id: &ChangeIdRef, pathspecs: &[Pathspec]) -> Result<()> {
        self.store.update(&BTreeSet::new(), change_id, |txn, change| {
            let (workspace_id, pathspecs) = (change.checked_out()?.id().into_owned(), pathspecs.to_vec());
            txn.defer(move |txn| txn.workspace(workspace_id.to_ref())?.discard(&pathspecs));
            Ok(())
        })
    }

    /// Merge `change_id` into its one parent and archive it unless it is permanent. Conflicts landing in a root are
    /// errors, since a root is never searched for them: rebase and resolve them first. Safeguards not in `allow`
    /// refuse, checked last so that allowing them cannot run into an error. A change with a forge change is merged
    /// by the forge instead, once the same has been weighed; see [`Self::land_through_forge`]. Once landed,
    /// the change's open children have their parents fixed, which keeps their bases since it
    /// landed; children this repository has yet to see are left to fix their own.
    pub fn land(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<Landing> {
        let landing = match self.forge_merge(change_id, allow)? {
            Some(merge) => self.land_through_forge(&merge)?,
            None => Landing::Landed { into: self.land_recording(change_id, allow, true)? },
        };
        if let Landing::Landed { .. } = landing {
            for child in self.children(change_id)? {
                self.fix_parents(&child, &BTreeSet::new())?;
            }
        }
        Ok(landing)
    }

    /// What [`Self::land`] would return, refuse or fail with, landing nothing.
    pub fn land_dry_run(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<ChangeId> {
        self.land_recording(change_id, allow, false)
    }

    /// What of review keeps `change_id` from landing into its one parent, whoever asks and whatever
    /// they would allow; nothing once its review lets it land.
    pub fn review_left(&self, change_id: &ChangeIdRef) -> Result<Vec<Safeguard>> {
        self.store.query(|txn| review_left(txn, change_id))
    }

    fn land_recording(
        &self,
        change_id: &ChangeIdRef,
        allow: &BTreeSet<SafeguardKind>,
        record: bool,
    ) -> Result<ChangeId> {
        let parent_id = self.store.query(|txn| landing_parent(txn.change(change_id)?))?;
        let ops = [ChangeOp::Update(change_id), ChangeOp::Update(&parent_id)];
        self.store.transact(allow, &ops, |txn, [child, parent]| {
            if child.archived {
                Err(format!("{change_id} is archived"))?;
            }
            let before = parent.tip;
            let landed = parent.land(child, land_message(child))?;
            let conflicts: BTreeSet<RepoPath> = child.conflicted_files()?.into_iter().chain(landed).collect();
            if !conflicts.is_empty() && parent.is_root() {
                Err(format!("{change_id} would land conflicts in {parent_id}, a root; rebase and resolve first"))?;
            }

            txn.check_owner(change_id)?;
            txn.check_parents_fixed(child)?;
            for safeguard in review_safeguards(child, txn.change(&parent_id)?)? {
                txn.check(safeguard);
            }
            if let Some(files) = NEBTreeSet::try_from_set(conflicts) {
                txn.check(Safeguard::Conflicted { files });
            }
            if let Some(workspace) = child.workspace()?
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
            if !parent.is_root() {
                carry_review(child, parent, before)?;
            }
            let bases = child.bases()?;
            child.landed = Some(Landed { revision: child.tip, bases, commit: parent.tip });
            parent.received.insert(parent.tip, change_id.to_owned());
            if !child.permanent {
                child.archived = true;
            }
            parent.follow()?;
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
        self.store.update(allow, change_id, |txn, change| {
            let targets = rebase_targets(change, onto)?;
            txn.check_owner(change_id)?;
            txn.check_parents_fixed(change)?;
            if let Some(files) = NEBTreeSet::try_from_set(change.conflicted_files()?) {
                txn.check(Safeguard::Conflicted { files });
            }
            for target in &targets {
                // A parent already merged in brings nothing, conflicts included.
                if txn.is_predecessor(txn.tip(target)?, change.tip)? {
                    continue;
                }
                if let Some(files) = NEBTreeSet::try_from_set(txn.change(target)?.conflicted_files()?) {
                    txn.check(Safeguard::ParentConflicted { parent: target.clone(), files });
                }
            }

            let mut rebase = Rebase { merged: BTreeSet::new(), conflicts: BTreeSet::new(), remaining: BTreeSet::new() };
            let mut targets = targets.into_iter();
            for parent_id in targets.by_ref() {
                if let Some(conflicts) = change.merge(&parent_id, txn.tip(&parent_id)?, "rebase")? {
                    rebase.merged.insert(parent_id);
                    rebase.conflicts = conflicts;
                    if !rebase.conflicts.is_empty() {
                        break;
                    }
                }
            }
            rebase.remaining = targets.collect();
            change.follow()?;
            Ok(rebase)
        })
    }

    pub fn archive(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            if change.archived {
                return Ok(());
            }
            if let Some(children) = NEBTreeSet::try_from_set(open_children(txn, change_id)?) {
                txn.check(Safeguard::OpenChildren { children });
            }
            if change.permanent {
                txn.check(Safeguard::Permanent);
            }
            change.archived = true;
            Ok(())
        })
    }

    pub fn unarchive(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            if !change.archived {
                return Ok(());
            }
            change.archived = false;
            txn.check_parents_fixed(change)
        })
    }

    pub fn add_owner(&self, change_id: &ChangeIdRef, owner: &Identity) -> Result<()> {
        self.store.update(&BTreeSet::new(), change_id, |_txn, change| {
            change.owners.insert(owner.clone());
            Ok(())
        })
    }

    pub fn remove_owner(
        &self,
        change_id: &ChangeIdRef,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            if !change.owners.remove(owner) {
                return Ok(());
            }
            if *owner != txn.identity()? {
                txn.check(Safeguard::RemovesOthers { owners: nebts![owner.clone()] });
            }
            if change.owners.is_empty() {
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
        self.store.update(allow, change_id, |txn, change| {
            if change.owners == *owners {
                return Ok(());
            }
            let you = txn.identity()?;
            let others = change.owners.difference(owners).filter(|owner| **owner != you).cloned().collect();
            if let Some(others) = NEBTreeSet::try_from_set(others) {
                txn.check(Safeguard::RemovesOthers { owners: others });
            }
            if owners.is_empty() {
                txn.check(Safeguard::Ownerless);
            }
            change.owners.clone_from(owners);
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
        self.store.update(allow, change_id, |txn, change| {
            if !change.parents.insert(parent_id.to_owned()) {
                return Ok(());
            }
            if parent_id == change_id {
                Err(format!("{change_id} cannot be its own parent"))?;
            }
            if txn.ancestors(parent_id)?.contains(change_id) {
                Err(format!("{parent_id} descends from {change_id}, so it cannot be its parent"))?;
            }
            txn.check_parents_fixed(change)?;
            let parents = NEBTreeSet::try_from_set(change.parents.clone()).expect("a parent was just added");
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
        self.store.update(allow, change_id, |txn, change| {
            let before = change.base()?;
            if !change.parents.remove(parent_id) {
                return Ok(());
            }
            if change.base()? != before {
                txn.check(Safeguard::BaseMoves { removed: nebts![parent_id.to_owned()] });
            }
            if change.is_root() {
                txn.check(Safeguard::Parentless);
            }
            Ok(())
        })
    }

    /// Replace `change_id`'s archived parents with their own and drop those already an ancestor
    /// of another, see `Change::fixed_parents`. A parent archived without landing takes the
    /// base back with it, which refuses unless allowed.
    pub fn fix_parents(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            let before = change.base()?;
            let fixed = change.fixed_parents()?;
            let unfixed = std::mem::replace(&mut change.parents, fixed);
            if change.base()? != before {
                let removed = NEBTreeSet::try_from_set(&unfixed - &change.parents)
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
        self.store.update(&BTreeSet::new(), change_id, |txn, change| {
            let revision = head.unwrap_or(change.tip);
            let you = txn.identity()?;
            let left: Vec<ChangedFile> = review_diffs(change, &you, &[])?.into_iter().map(|diff| diff.file).collect();
            let review = change.review.entry(you).or_default();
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
        self.store.update(allow, change_id, |txn, change| {
            let you = txn.identity()?;
            if !review_diffs(change, &you, &[])?.is_empty() {
                txn.check(Safeguard::Unreviewed { reviewers: NEBTreeSet::new(you.clone()) });
            }
            if change.endorsers.insert(you.clone()) {
                if change.reviewing == Reviewing::None && change.owners.contains(&you) {
                    change.reviewing = Reviewing::Owners;
                }
                open_to_all(change)?;
            }
            Ok(())
        })
    }

    pub fn unendorse(&self, change_id: &ChangeIdRef) -> Result<()> {
        self.store.update(&BTreeSet::new(), change_id, |txn, change| {
            change.endorsers.remove(&txn.identity()?);
            Ok(())
        })
    }

    pub fn set_title(&self, change_id: &ChangeIdRef, title: Option<String>) -> Result<()> {
        self.store.update(&BTreeSet::new(), change_id, |_txn, change| {
            change.title = title;
            Ok(())
        })
    }

    /// Set `change_id`'s description; `None` or an empty text clears it.
    /// Line endings are stored as `\n` whatever the platform wrote, so the same text is the same
    /// description everywhere it is compared.
    pub fn set_description(&self, change_id: &ChangeIdRef, description: Option<String>) -> Result<()> {
        let description = description.map(|text| text.replace("\r\n", "\n")).filter(|text| !text.is_empty());
        self.store.update(&BTreeSet::new(), change_id, |_txn, change| {
            change.description = description;
            Ok(())
        })
    }

    pub fn set_permanent(
        &self,
        change_id: &ChangeIdRef,
        permanent: bool,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            if change.permanent == permanent {
                return Ok(());
            }
            if change.archived {
                Err(format!("{change_id} is archived"))?;
            }
            txn.check_owner(change_id)?;
            if permanent {
                let mut impermanent = BTreeSet::new();
                for parent_id in &change.parents {
                    let parent = txn.standing(parent_id)?;
                    // A root never lands, so is as permanent as a change gets.
                    if !parent.permanent && !parent.parents.is_empty() {
                        impermanent.insert(parent_id.clone());
                    }
                }
                if let Some(parents) = NEBTreeSet::try_from_set(impermanent) {
                    txn.check(Safeguard::ImpermanentParents { parents });
                }
            }
            change.permanent = permanent;
            Ok(())
        })
    }

    pub fn set_reviewing(
        &self,
        change_id: &ChangeIdRef,
        reviewing: Reviewing,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            if change.reviewing == reviewing {
                return Ok(());
            }
            txn.check_owner(change_id)?;
            if reviewing == Reviewing::All {
                let minimum = change.config()?.minimum_owners.get();
                if change.owners.len() < minimum {
                    txn.check(Safeguard::FewOwners { owners: change.owners.len(), minimum });
                }
            }
            change.reviewing = reviewing;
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
    /// The changes waiting on `viewer`: those up for review with files they have left to review
    /// (see `review_diffs`), open or landed, since review left on a change stays due after its
    /// land, the open ones they own whose next step is theirs to take, and the open ones adding a
    /// `TODO` that asks them. The changes `viewer` waits on: every open one they own, since
    /// owners are to see those through, whoever they wait on, and the open ones adding a `TODO`
    /// they wrote for another to act on. And every change checked out in this device's workspaces, archived or not,
    /// since those are still active here. Each comes with its ancestors as context. Also how long ago
    /// this device last synced, since every section is only as fresh as that.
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
                changes.insert(id.clone(), txn.change(&id)?);
            }
            // TODO-someday(joel): a next step, the files left to review, the `TODO`s added and a
            // workspace's status are each worked out afresh for every change on every render; keep them by the refs
            // they were read from.
            // TODO-someday(joel): every landed change is searched for review left on every render,
            // which grows with the repository's history; the keeping above would bound it.
            let mut inbox = BTreeMap::new();
            let mut outbox = BTreeMap::new();
            let mut blocked = BTreeSet::new();
            for (id, change) in &changes {
                let owner = change.owners.contains(viewer);
                let pending = owner && !change.archived;
                let step = if pending { next_step(txn, id, viewer)? } else { None };
                if step.as_ref().is_some_and(NextStep::blocked) {
                    blocked.insert(id.clone());
                }
                let reviewing = reviewing(change);
                let asked = match owner {
                    true => reviewing != Reviewing::None,
                    false => reviewing == Reviewing::All,
                };
                // Review left on a change stays due after its land, unlike on one archived unlanded.
                let due = asked && (!change.archived || change.landed_at().is_some());
                let files = if due { NonZeroUsize::new(review_diffs(change, viewer, &[])?.len()) } else { None };
                let status = match (step.as_ref().filter(|step| step.awaits(viewer)), files) {
                    (Some(NextStep::Review { .. }) | None, Some(files)) => Some(HomeStatus::Review { files }),
                    (Some(NextStep::Endorse { .. }), _) => Some(HomeStatus::Endorse),
                    (Some(step), _) => Some(HomeStatus::Owned { next_step: step.clone() }),
                    (None, None) => None,
                };
                // Those of a change no longer open went with it, or were dropped.
                let mut todos = if change.archived { Vec::new() } else { added_todos(txn, change)? };
                todos.retain(|todo| todo.kind == TodoKind::Now);
                let asking = todos.iter().filter(|todo| todo.asks(viewer, &change.owners)).count();
                if status.is_some() || asking > 0 {
                    inbox.insert(id.clone(), HomeDetail { status, todos: asking });
                }
                let awaited = todos.iter().filter(|todo| todo.awaited_by(viewer, &change.owners)).count();
                if pending || awaited > 0 {
                    let status = step.map(|next_step| HomeStatus::Owned { next_step });
                    outbox.insert(id.clone(), HomeDetail { status, todos: awaited });
                }
            }
            let checked_out = match self.audience {
                Audience::Elsewhere => None,
                Audience::Here => Some(checked_out(txn, &changes)?),
            };
            Ok(Home {
                viewer: viewer.clone(),
                last_sync,
                inbox: home_graph(&changes, inbox, &blocked, &trunk),
                outbox: home_graph(&changes, outbox, &blocked, &trunk),
                workspaces: checked_out.map(|checked_out| home_graph(&changes, checked_out, &blocked, &trunk)),
            })
        })
    }

    pub fn home_page(&self, viewer: &Identity) -> Result<Page> { Page::home(&self.home(viewer)?) }
}

// TODO-someday(joel): I don't really like page logic living here?
/// See [`Cabaret::show_page`].
fn show_page<'txn>(txn: &'txn Transaction<'txn>, audience: Audience, at: ChangeAt<'_>) -> Result<Page> {
    let change_id = at.change;
    let change = snapshot(txn, at)?;
    let mut page = match at.land {
        Some(_) => Page::land(change_id, &change),
        None => {
            let workspace = match (audience, &change.workspace) {
                (Audience::Elsewhere, _) => CheckedOut::Hidden,
                (Audience::Here, Some(workspace)) => CheckedOut::In(txn.workspace(workspace.to_ref())?.path()),
                (Audience::Here, None) => CheckedOut::Nowhere,
            };
            let you = txn.identity()?;
            Page::show(
                change_id,
                &change,
                workspace,
                next_step(txn, change_id, &you)?.as_ref(),
                &you,
                cabaret_config::get::<Hints>(&txn.repo)?.unwrap_or_default(),
                &behind(txn, change_id)?,
            )
        }
    };
    let (metadata, branch) = viewed(txn, at)?;
    page.append(Page::landed(&branch.landed(&metadata)?));
    Ok(page)
}

/// See [`Cabaret::files_page`].
fn files_page<'txn>(
    txn: &'txn Transaction<'txn>,
    audience: Audience,
    at: ChangeAt<'_>,
    view: DiffView,
    pathspecs: &[Pathspec],
) -> Result<Page> {
    let diff = view_diff(txn, audience, at, view, pathspecs)?;
    let counted = diff.files.len() <= COUNTED_FILES;
    let files = diff
        .files
        .into_iter()
        .map(|diff| {
            let counts = match counted {
                true => {
                    let (before, after) = sides(txn, &diff)?;
                    Some(LineCounts::new(before.as_ref(), after.as_ref()))
                }
                false => None,
            };
            Ok((diff.file, counts))
        })
        .collect::<Result<Vec<_>>>()?;
    let (metadata, _) = viewed(txn, at)?;
    Ok(Page::files(at, metadata.title.as_deref(), view, &files))
}

/// See [`Cabaret::view_diff`].
fn view_diff<'txn>(
    txn: &'txn Transaction<'txn>,
    audience: Audience,
    at: ChangeAt<'_>,
    view: DiffView,
    pathspecs: &[Pathspec],
) -> Result<ViewDiff> {
    let (metadata, branch) = viewed(txn, at)?;
    let tip = branch.tip;
    let files = match view {
        DiffView::Diff => diffs(&metadata, &branch, pathspecs)?,
        DiffView::Review => review_diffs(&metadata, &branch, &txn.identity()?, pathspecs)?,
        DiffView::Workspace if audience == Audience::Elsewhere => Err("workspaces are not shown here")?,
        DiffView::Workspace => {
            let change_id = unlanded(at)?;
            let workspace = branch.checked_out()?;
            // One read of the disk, so every file listed is in the saved commit.
            let tree = workspace.saved_tree(pathspecs)?;
            let saved = txn.commit(tree, vec![tip], change_id.as_bstr())?;
            workspace.saved_changes(tree)?.into_iter().map(|file| FileDiff::new(file, tip, saved)).collect()
        }
    };
    Ok(ViewDiff { tip, files: in_reading_order(txn, files)? })
}

/// The tabs over `at`'s pages, with `view`'s showing (`None` for its show page). A land
/// has no workspace to show.
fn change_tabs<'txn>(
    txn: &'txn Transaction<'txn>,
    audience: Audience,
    at: ChangeAt<'_>,
    view: Option<DiffView>,
) -> Result<Page> {
    let (metadata, branch) = viewed(txn, at)?;
    let workspace = match (audience, at.land) {
        (Audience::Elsewhere, _) | (_, Some(_)) => CheckedOut::Hidden,
        (Audience::Here, None) => match branch.workspace()? {
            Some(workspace) => CheckedOut::In(txn.workspace(workspace.to_ref())?.changed_files(&[])?.len()),
            None => CheckedOut::Nowhere,
        },
    };
    let counts = TabCounts {
        diff: branch.changed_files(&metadata, &[])?.len(),
        review: review_diffs(&metadata, &branch, &txn.identity()?, &[])?.len(),
        workspace,
    };
    Ok(Page::change_tabs(at, view, counts, cabaret_config::get::<Hints>(&txn.repo)?.unwrap_or_default()))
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
            checked_out.insert(id.clone(), HomeStatus::Workspace { path, state }.into());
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
    let change = txn.change(change_id)?;
    if change.archived {
        return Ok(None);
    }
    let Some(parents) = NEBTreeSet::try_from_set(change.parents.clone()) else { return Ok(None) };

    // The queue lands or drops it whatever else has happened since it was queued.
    if let (Some(Queue::Queued), [into]) = (&change.queue, parents.iter().collect::<Vec<_>>().as_slice()) {
        return Ok(Some(NextStep::Queued { into: (*into).clone() }));
    }

    // Fix broken states if present
    if change.fixed_parents()? != change.parents {
        return Ok(Some(NextStep::FixParents));
    }
    if let Some(files) = NEBTreeSet::try_from_set(change.conflicted_files()?) {
        return Ok(Some(NextStep::ResolveConflicts { files }));
    }
    if let Some(broken) = NEBTreeMap::try_from_map(change.asked()?.broken) {
        return Ok(Some(NextStep::FixObligations { broken }));
    }

    // Work towards landing
    if change.changed_files(&[])?.is_empty() {
        return Ok(Some(NextStep::AddCode));
    }
    let mut unreviewed = unreviewed(change)?;
    if change.reviewing == Reviewing::Owners
        && unreviewed.is_disjoint(&change.owners)
        && change.unendorsed().is_empty()
        && change.owners.len() < change.config()?.minimum_owners.get()
    {
        return Ok(Some(NextStep::AddOwners));
    }
    let awaited = !unreviewed.is_empty();
    match change.reviewing {
        Reviewing::None => unreviewed.clear(),
        Reviewing::Owners => unreviewed.retain(|reviewer| change.owners.contains(reviewer)),
        Reviewing::All => {}
    }
    // Parents keep moving, so catching up with them waits behind what `viewer` has to do
    // themselves, but goes ahead of waiting on others, who are then spared reviewing twice.
    let catch_up = || catching_up(txn, change);
    let unendorsed = NEBTreeSet::try_from_set(change.unendorsed());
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
    // Up for review by all with too few owners only by allowing it, which landing asks again.
    if change.owners.len() < change.config()?.minimum_owners.get() {
        return Ok(Some(NextStep::AddOwners));
    }
    Ok(Some(match parents.iter().collect::<Vec<_>>().as_slice() {
        [into] => match &change.queue {
            Some(Queue::Dropped { reason }) => NextStep::LandAgain { into: (*into).clone(), reason: reason.clone() },
            Some(Queue::Queued) | None => NextStep::Land { into: (*into).clone() },
        },
        _ => NextStep::LandParents { parents },
    }))
}

/// The parents of `change_id` that have moved on since it last took them in, none once archived.
fn behind<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
    let change = txn.change(change_id)?;
    if change.archived { Ok(BTreeSet::new()) } else { stale(txn, change) }
}

/// Those of `change`'s parents whose tip it has yet to take in.
fn stale<'txn>(txn: &'txn Transaction<'txn>, change: &Change<'txn>) -> Result<BTreeSet<ChangeId>> {
    let mut stale = BTreeSet::new();
    for parent in &change.parents {
        if !txn.is_predecessor(txn.tip(parent)?, change.tip)? {
            stale.insert(parent.clone());
        }
    }
    Ok(stale)
}

/// The step that brings `change` up to date with its parents that have moved on, if any have.
fn catching_up<'txn>(txn: &'txn Transaction<'txn>, change: &Change<'txn>) -> Result<Option<NextStep>> {
    let stale = stale(txn, change)?;
    let mut conflicted = BTreeSet::new();
    for parent in &stale {
        if !txn.change(parent)?.conflicted_files()?.is_empty() {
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
fn open_to_all(change: &mut Change<'_>) -> Result<()> {
    if change.reviewing != Reviewing::Owners
        || !change.unendorsed().is_empty()
        || change.owners.len() < change.config()?.minimum_owners.get()
    {
        return Ok(());
    }
    for owner in change.owners.iter().filter(|owner| change.reviews_every_file(owner)) {
        if !change.review_files(change.reviewed(owner), &[])?.is_empty() {
            return Ok(());
        }
    }
    change.reviewing = Reviewing::All;
    Ok(())
}

/// Who a change is up for review by. A landed one is past being held back from anyone, so
/// whoever it asks has their review of it left, whatever stage it landed at.
fn reviewing(change: &Change<'_>) -> Reviewing {
    match change.landed_at() {
        Some(_) => Reviewing::All,
        None => change.reviewing,
    }
}

/// The files `reviewer` has left to review of a change, restricted to `pathspecs` (all when
/// empty); see `Change::review_diffs`. An owner reviews every file, unless they wrote the change
/// on its forge; see [`Change::reviews_every_file`]. Anyone else reviews the files
/// that obligations ask them for, and only once the change is up for review by all; broken
/// obligations ask nobody, being the owners' to fix first.
fn review_diffs(change: &Change<'_>, reviewer: &Identity, pathspecs: &[Pathspec]) -> Result<Vec<FileDiff>> {
    let mut diffs = change.review_diffs(change.reviewed(reviewer), pathspecs)?;
    if change.reviews_every_file(reviewer) {
        return Ok(diffs);
    }
    if reviewing(change) != Reviewing::All {
        return Ok(Vec::new());
    }
    let asked = change.asked()?;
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
/// nobody, and are refused on their own.
fn unreviewed(change: &Change<'_>) -> Result<BTreeSet<Identity>> {
    let mut reviewers = BTreeSet::new();
    for owner in change.owners.iter().filter(|owner| change.reviews_every_file(owner)) {
        if !change.review_files(change.reviewed(owner), &[])?.is_empty() {
            reviewers.insert(owner.clone());
        }
    }
    reviewers.extend(change.asked()?.block.into_keys());
    Ok(reviewers)
}

/// See [`Cabaret::review_left`].
pub fn review_left<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<Vec<Safeguard>> {
    let change = txn.change(change_id)?;
    if change.archived {
        Err(format!("{change_id} is archived"))?;
    }
    review_safeguards(change, txn.change(&landing_parent(change)?)?)
}

/// What of review keeps `child` from landing into `parent`: files its reviewers have left,
/// obligations that cannot be read, owners yet to endorse or too few of them, so that nobody but
/// its author need have read it, and review left of the parent itself.
fn review_safeguards(child: &Change<'_>, parent: &Change<'_>) -> Result<Vec<Safeguard>> {
    let mut safeguards = Vec::new();
    if let Some(reviewers) = NEBTreeSet::try_from_set(unreviewed(child)?) {
        safeguards.push(Safeguard::Unreviewed { reviewers });
    }
    let broken = child.asked()?.broken;
    if let Some(files) = NEBTreeSet::try_from_set(broken.into_keys().collect()) {
        safeguards.push(Safeguard::BrokenObligations { files });
    }
    if let Some(owners) = NEBTreeSet::try_from_set(child.unendorsed()) {
        safeguards.push(Safeguard::Unendorsed { owners });
    }
    let minimum = child.config()?.minimum_owners.get();
    if child.owners.len() < minimum {
        safeguards.push(Safeguard::FewOwners { owners: child.owners.len(), minimum });
    }
    // A root has no diff of its own to review.
    if !parent.is_root()
        && let Some(reviewers) = NEBTreeSet::try_from_set(unreviewed(parent)?)
    {
        safeguards.push(Safeguard::ParentUnreviewed { parent: parent.id().to_owned(), reviewers });
    }
    Ok(safeguards)
}

/// The files each reviewer of a change has left to review. Its reviewers are its owners, who
/// review every file, and whoever else obligations ask or has marked files, who reviews what
/// obligations still ask them for.
fn left_to_review(change: &Change<'_>) -> Result<BTreeMap<Identity, BTreeSet<RepoPath>>> {
    let mut left: BTreeMap<Identity, BTreeSet<RepoPath>> =
        change.reviewers().into_iter().map(|reviewer| (reviewer.clone(), BTreeSet::new())).collect();
    let asked = change.asked()?;
    for (reviewer, files) in asked.block.into_iter().chain(asked.follow) {
        left.entry(reviewer).or_default().extend(files);
    }
    for owner in change.owners.iter().filter(|owner| change.reviews_every_file(owner)) {
        let files = change.review_files(change.reviewed(owner), &[])?;
        left.insert(owner.clone(), files.iter().map(|file| file.path().clone()).collect());
    }
    Ok(left)
}

/// Carry review across the land of `child` into `parent`, which the land moved from `before`
/// to its tip, so that nobody reads the child's work twice. It is carried for whoever
/// reviews either change, by what they had left of each before the land, one who does not review a
/// change having nothing left of it:
///
/// - Nothing left of the child, or nothing left of the parent: what the land brought them to review in the parent is
///   marked reviewed at the landed tip. Files they already had left of the parent stay left, and with them what the
///   child did to those files.
/// - Something left of both: what they had left of the child is marked reviewed at its tip, since they will read it as
///   part of the parent.
pub fn carry_review<'txn>(child: &mut Change<'txn>, parent: &mut Change<'txn>, before: RevisionId) -> Result<()> {
    let left_of_child = left_to_review(child)?;
    let left_before = left_to_review(&parent.at(before))?;
    let left_landed = left_to_review(parent)?;
    let none = BTreeSet::new();
    let reviewers: BTreeSet<&Identity> =
        left_of_child.keys().chain(left_before.keys()).chain(left_landed.keys()).collect();
    for reviewer in reviewers {
        let [left_of_child, left_before, left_landed] =
            [&left_of_child, &left_before, &left_landed].map(|left| left.get(reviewer).unwrap_or(&none));
        let (change, files) = match left_of_child.is_empty() || left_before.is_empty() {
            true => (&mut *parent, left_landed - left_before),
            false => (&mut *child, left_of_child.clone()),
        };
        if !files.is_empty() {
            let revision = change.tip;
            change.review.entry(reviewer.clone()).or_default().extend(files.into_iter().map(|file| (file, revision)));
        }
    }
    Ok(())
}

/// The open changes landing into `change_id`.
fn open_children<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
    let mut children = BTreeSet::new();
    for id in txn.changes()? {
        let change = txn.change(&id)?;
        if !change.archived && change.parents.contains(change_id) {
            children.insert(id);
        }
    }
    Ok(children)
}

/// `at`'s change: as committed, or as its land left it; see [`Change::at_land`].
fn viewed<'txn>(txn: &'txn Transaction<'txn>, at: ChangeAt<'_>) -> Result<Cow<'txn, Change<'txn>>> {
    let ChangeAt { change, land } = at;
    let Some(commit) = land else { return Ok(Cow::Borrowed(txn.change(change)?)) };
    let landed = Change::at_land(txn, change, commit)?;
    Ok(Cow::Owned(landed.ok_or_else(|| format!("{change} never landed as {commit}"))?))
}

/// A land is checked out nowhere, whatever holds its change now.
fn snapshot<'txn>(txn: &'txn Transaction<'txn>, at: ChangeAt<'_>) -> Result<ChangeSnapshot> {
    let snapshot = viewed(txn, at)?.snapshot()?;
    Ok(match at.land {
        None => snapshot,
        Some(_) => ChangeSnapshot { workspace: None, ..snapshot },
    })
}

/// The change `at` is of, which only as it now is has a workspace.
fn unlanded(at: ChangeAt<'_>) -> Result<&ChangeIdRef> {
    match at.land {
        None => Ok(at.change),
        Some(_) => Err(format!("{} as it landed is in no workspace", at.change))?,
    }
}

/// The files `change` changes from its base to its tip, restricted to `pathspecs` (all when
/// empty), with the revisions holding both sides of each.
fn sides(txn: &Transaction<'_>, diff: &FileDiff) -> Result<(Option<FileVersion>, Option<FileVersion>)> {
    let version = |revision: Option<RevisionId>, path: &RepoPath| -> Result<Option<FileVersion>> {
        let Some(revision) = revision else { return Ok(None) };
        Ok(Some(txn.blob(revision, path)?.expect("a changed file is on the side it differs on")))
    };
    Ok((version(diff.before, diff.file.source())?, version(diff.after, diff.file.path())?))
}

/// `files` in [`reading_order`], which goes by their paths alone when there are too many to read.
// TODO-someday(joel): pages read and diff these sides again; keep the order per pair of trees instead.
fn in_reading_order(txn: &Transaction<'_>, files: Vec<FileDiff>) -> Result<Vec<FileDiff>> {
    let read = files.len() <= COUNTED_FILES;
    let files = files
        .into_iter()
        .map(|diff| {
            let added = match read {
                true => {
                    let (before, after) = sides(txn, &diff)?;
                    Hunks::new(before.as_ref(), after.as_ref()).added()
                }
                false => String::new(),
            };
            Ok((diff, added))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(reading_order(files, |diff| diff.file.path()))
}

/// The `TODO`s of every kind on the lines `change` adds from its base to its tip, in file then
/// line order.
fn added_todos<'txn>(txn: &'txn Transaction<'txn>, change: &Change<'txn>) -> Result<Vec<Todo>> {
    let mut todos = Vec::new();
    for diff in diffs(change, &[])? {
        let (before, after) = sides(txn, &diff)?;
        todos.extend(Todo::added(diff.file.path(), before.as_ref(), after.as_ref()));
    }
    Ok(todos)
}

fn diffs(change: &Change<'_>, pathspecs: &[Pathspec]) -> Result<Vec<FileDiff>> {
    let base = change.base()?;
    let files = change.changed_files(pathspecs)?;
    Ok(files.into_iter().map(|file| FileDiff::new(file, base, change.tip)).collect())
}

/// The one parent `change` lands into.
fn landing_parent(change: &Change<'_>) -> Result<ChangeId> {
    let change_id = change.id();
    match change.parents.iter().collect::<Vec<_>>().as_slice() {
        [] => Err(format!("{change_id} cannot land while it has no parents"))?,
        [_, _, ..] => Err(format!("{change_id} cannot land while it has multiple parents"))?,
        [parent] => Ok((*parent).clone()),
    }
}

/// The message of the commit that lands `change`: its title, its description, and its id as a
/// trailer, so that the parent's history names each change landed in it.
pub fn land_message(change: &Change<'_>) -> String {
    let change_id = change.id();
    let title = change.title.clone().unwrap_or_else(|| change_id.to_string());
    let description = change.description.iter().map(|description| format!("{}\n\n", description.trim_end()));
    format!("{title}\n\n{}Change: {change_id}\n", description.collect::<String>())
}

/// The parents rebasing onto `onto`, or onto every parent when `None`, merges in.
fn rebase_targets(change: &Change<'_>, onto: Option<&ChangeIdRef>) -> Result<BTreeSet<ChangeId>> {
    let change_id = change.id();
    let parents = &change.parents;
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
    changes: &BTreeMap<ChangeId, &Change<'_>>,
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
        let change = changes[&id];
        let parents: BTreeSet<ChangeId> = change.parents.iter().filter(|id| drawn(id)).cloned().collect();
        frontier.extend(parents.iter().cloned());
        let node = HomeNode {
            title: change.title.clone(),
            detail: selected.remove(&id),
            archived: change.archived,
            blocked: blocked.contains(&id),
            parents,
        };
        nodes.insert(id, node);
    }
    HomeGraph { nodes }
}
