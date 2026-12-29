use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use cabaret_config::{Hints, SyncedAt};
use cabaret_page::{
    ChangeBody, ChangePage, CheckedOut, DiffView, Home, HomeDetail, HomeGraph, HomeKey, HomeLand, HomeNode, HomeStatus,
    LastSync, LeftLanded, NextStep, Overview, Page, Route, Standing, TabCounts, Text, Urgency, WorkspaceState, name,
};
use cabaret_types::{
    Actor, ChangeAt, ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, Cr, CrKind, Error, FileDiff, FileVersion,
    Hunks, Identity, Land, Landing, LineCounts, Pathspec, RepoPath, Result, Reviewing, RevisionId, ViewDiff,
    log::LogAction,
    reading_order,
    safeguard::{MIN_CHOSEN_ID, Safeguard, SafeguardKind},
};
use gix::refs::{FullName, Target};
use nonempty_collections::{NEBTreeMap, NEBTreeSet, NonEmptyIterator, nebts};

use crate::{
    crs,
    review::carry_review,
    transaction::{Change, ChangeOp, Landed, Queue, Status, Store, Transaction, pathspec_search},
};

/// Marks a project directory, one holding the bare repository `.bare` beside one workspace per
/// change, as the repository's own: git commands work from it and nothing else shares it.
const GITFILE: &str = "gitdir: ./.bare\n";

/// Beyond this many files a view skips reading them, to count their lines or to order them by what
/// they mention, so that a huge change lists quickly.
const COUNTED_FILES: usize = 100;

/// Where a new change goes, by what it is to those already there.
#[derive(Clone, Copy, Debug)]
pub enum Place<'a> {
    ChildOf(&'a NEBTreeSet<ChangeId>),
    /// Goes between this change and its present parents.
    ParentOf(&'a ChangeIdRef),
}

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
    homes: Arc<Mutex<Homes>>,
}

/// The sections of each viewer's home that are the same until `as_of` is not.
#[derive(Default)]
struct Homes {
    as_of: HomesAsOf,
    sections: BTreeMap<Identity, HomeSections>,
}

/// What home is read from: where the refs point, and the day, as review of what landed stops being due
/// after so many.
type HomesAsOf = (Vec<(FullName, Target)>, i64);

#[derive(Clone)]
struct HomeSections {
    inbox: HomeGraph,
    outbox: HomeGraph,
    workspaces: Option<HomeGraph>,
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
    fn from(repo: gix::ThreadSafeRepository) -> Self {
        Self { store: repo.into(), audience: Audience::default(), homes: Arc::default() }
    }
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
        Ok(Self { store: Store::open(dir)?, audience: Audience::default(), homes: Arc::default() })
    }

    /// The same repository acting as `actor`.
    pub fn acting_as(&self, actor: Actor) -> Self {
        let Store { repo, locks, virtual_merges, .. } = &self.store;
        let store =
            Store { repo: repo.clone(), locks: locks.clone(), virtual_merges: Arc::clone(virtual_merges), actor };
        Self { store, audience: self.audience, homes: Arc::clone(&self.homes) }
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

    pub fn changes(&self) -> Result<BTreeSet<ChangeId>> { self.store.query(|txn| txn.changes()) }

    /// The changes not archived.
    pub fn open_changes(&self) -> Result<Vec<ChangeId>> {
        self.store.query(|txn| {
            let mut open = Vec::new();
            for change in txn.changes()? {
                if !txn.change(&change)?.archived {
                    open.push(change);
                }
            }
            Ok(open)
        })
    }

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

    /// Everyone who owns, endorsed or reviewed a change.
    pub fn people(&self) -> Result<BTreeSet<Identity>> {
        self.store.query(|txn| {
            let mut people = BTreeSet::new();
            for change in txn.changes()? {
                let change = txn.change(&change)?;
                let reviewers = change.review.keys().chain(change.reviewed_whole.keys());
                people.extend(change.owners.iter().chain(&change.endorsers).chain(reviewers).cloned());
            }
            Ok(people)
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

    /// The name of `change_id`, which its log tells whether or not it has a branch.
    pub fn name(&self, change_id: &ChangeIdRef) -> Result<String> {
        self.store.query(|txn| Ok(name(change_id, txn.logged(change_id)?.title.as_deref())))
    }

    /// What to call `change_id` in a sentence: its title, quoted, or its id when it has none.
    pub fn called(&self, change_id: &ChangeIdRef) -> Result<String> {
        self.store.query(|txn| Ok(txn.named(change_id)?.to_string()))
    }

    pub fn snapshot<'a>(&self, at: impl Into<ChangeAt<'a>>) -> Result<ChangeSnapshot> {
        let at = at.into();
        self.store.query(|txn| snapshot(txn, at))
    }

    /// The open changes with `change_id` as a parent, the inverse of `ChangeSnapshot::parents`.
    /// Archived changes are left out: every landed change keeps what it landed into forever.
    pub fn children(&self, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
        self.store.query(|txn| open_children(txn, change_id))
    }

    /// The open changes that are `through` or an ancestor of it, and have `after` as an ancestor in
    /// turn: each after all of its parents. There being none is an error.
    pub fn changes_between(&self, after: &ChangeIdRef, through: &ChangeIdRef) -> Result<Vec<ChangeId>> {
        self.store.query(|txn| {
            let mut between = Vec::new();
            for id in txn.ancestors(through)? {
                let ancestors = txn.ancestors(&id)?;
                if *id != *after && ancestors.contains(after) {
                    between.push((ancestors.len(), id));
                }
            }
            if between.is_empty() {
                Err(format!("{after} is not an ancestor of {through}"))?;
            }
            // A change has every ancestor its parents have and more, so counting them orders it after.
            between.sort();
            let mut open = Vec::new();
            for (_, id) in between {
                if !txn.change(&id)?.archived {
                    open.push(id);
                }
            }
            if open.is_empty() {
                Err(format!("every change after {after} up to {through} is archived"))?;
            }
            Ok(open)
        })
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

    /// The page `route` names, as this repository's identity sees it.
    pub fn page(&self, route: &Route) -> Result<Page> {
        let (at, view) = match route {
            Route::Home { section } => {
                return Ok(Page::Home { home: self.home(&self.identity()?)?, section: *section });
            }
            Route::Show { change, land } => (ChangeAt { change, land: *land }, None),
            Route::Files { view, change, land } => (ChangeAt { change, land: *land }, Some(*view)),
        };
        self.store.query(|txn| {
            let body = match view {
                None => ChangeBody::Overview(Box::new(overview(txn, self.audience, at)?)),
                Some(view) => ChangeBody::Files { view, files: listed_files(txn, self.audience, at, view, &[])? },
            };
            Ok(Page::Change(change_page(txn, self.audience, at, body)?))
        })
    }

    /// Whether pages name the keys that act on them.
    pub fn hints(&self) -> Result<Hints> { Ok(self.config::<Hints>()?.unwrap_or_default()) }

    /// The page `route` names, drawn as text for a UI, which calls changes by title.
    pub fn page_text(&self, route: &Route) -> Result<Text> {
        self.page(route)?.text(self.hints()?)?.calling(|change| self.called(change))
    }

    /// The change's overview drawn as text without the tabs of its page: as it now is, or as a
    /// land left it.
    pub fn show_text<'a>(&self, at: impl Into<ChangeAt<'a>>) -> Result<Text> {
        let at = at.into();
        Ok(self.store.query(|txn| overview(txn, self.audience, at))?.text(at.change, self.hints()?))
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

    /// The files `at`'s `view` diffs, restricted to `pathspecs` (all when empty), drawn as text
    /// without the tabs of their page.
    pub fn files_text<'a>(&self, at: impl Into<ChangeAt<'a>>, view: DiffView, pathspecs: &[Pathspec]) -> Result<Text> {
        let at = at.into();
        self.store.query(|txn| {
            let files = listed_files(txn, self.audience, at, view, pathspecs)?;
            Ok(Text::files(at, viewed(txn, at)?.title.as_deref(), view, &files))
        })
    }

    /// The diffs of the files `at`'s `view` diffs, restricted to `pathspecs` (all when empty).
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
            Ok(Page::Change(change_page(txn, self.audience, at, ChangeBody::Diff { view, files })?))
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
        self.store.query(|txn| view_diff(txn, self.audience, at, view, pathspecs))
    }

    /// The `CR`s of every kind `change_id` adds, rather than moves, from its base to its tip, in
    /// file then line order.
    pub fn added_crs(&self, change_id: &ChangeIdRef) -> Result<Vec<Cr>> {
        self.store.query(|txn| crs::added(txn.change(change_id)?))
    }

    /// The `CR`s of every kind that what is saved in the workspace holding `change_id` adds,
    /// committed or not, as [`Self::added_crs`] has those of its tip. An archived change adds
    /// nothing more.
    pub fn saved_crs(&self, change_id: &ChangeIdRef) -> Result<Vec<Cr>> {
        self.store.query(|txn| {
            let change = txn.change(change_id)?;
            if change.archived {
                return Ok(Vec::new());
            }
            crs::find(change, &change.saved_diffs(change.checked_out()?)?)
        })
    }

    /// The `CR`s of every kind anywhere in the files `change_id` has at its tip.
    pub fn tree_crs(&self, change_id: &ChangeIdRef) -> Result<Vec<Cr>> {
        self.store.query(|txn| {
            let roles = txn.change(change_id)?.roles()?;
            let mut crs = Vec::new();
            txn.each_file(txn.tip(change_id)?, |path, file| {
                crs.extend(Cr::all(&path, &file.data, &roles));
                Ok(())
            })?;
            Ok(crs)
        })
    }

    /// Every `CR` in `text`, that of the file at `path` in `at`, whether or not the change adds it.
    pub fn text_crs(&self, at: ChangeAt<'_>, path: &RepoPath, text: &str) -> Result<Vec<Cr>> {
        self.store.query(|txn| Ok(Cr::all(path, text.as_bytes(), &viewed(txn, at)?.roles()?)))
    }

    /// Create `change_id`, titled `title`, on `parent_ids`.
    pub fn create(
        &self,
        change_id: &ChangeIdRef,
        title: &str,
        parent_ids: &NEBTreeSet<ChangeId>,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.create_at(change_id, Place::ChildOf(parent_ids), owner, allow, |change| {
            change.set_title(Some(title.to_owned()))
        })
    }

    /// Create `change_id`, titled `title`, between `child_id` and its parents.
    pub fn create_parent(
        &self,
        change_id: &ChangeIdRef,
        title: &str,
        child_id: &ChangeIdRef,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.create_at(change_id, Place::ParentOf(child_id), owner, allow, |change| {
            change.set_title(Some(title.to_owned()))
        })
    }

    /// Create `change_id` at `place` undoing what `reverted_id` brought: its latest land, or for one
    /// that never landed, itself as it stands. It is titled for what it reverts without a `title`.
    /// Other work in the way conflicts, which is committed with markers as a rebase's is; the files
    /// so left are returned.
    pub fn create_revert(
        &self,
        change_id: &ChangeIdRef,
        title: Option<&str>,
        reverted_id: &ChangeIdRef,
        place: Place<'_>,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<BTreeSet<RepoPath>> {
        let (land, tip) = self.store.query(|txn| {
            let land = txn.logged(reverted_id)?.landed().map(|landed| landed.commit);
            Ok((land, viewed(txn, ChangeAt { change: reverted_id, land })?.tip))
        })?;
        self.create_at(change_id, place, owner, allow, |change| {
            // At the tip read above, as an unlanded one may have been committed to since.
            let reverted = viewed(change.txn(), ChangeAt { change: reverted_id, land })?.at(tip);
            match title {
                Some(title) => change.set_title(Some(title.to_owned()))?,
                // Not held to a title's length, which whoever titled the other had no reason to leave room in.
                None => {
                    let title = format!("Revert \"{}\"", name(reverted_id, reverted.title.as_deref()));
                    change.record(LogAction::SetTitle { title: Some(title) });
                }
            }
            let when = land.map_or_else(|| format!("as of {tip}"), |land| format!("landed as {land}"));
            change.describe(Some(format!("Undoes {reverted_id}, {when}.\n")));
            change.revert(&reverted)
        })
    }

    /// Create `change_id` at `place`, where `fill` gives it its title and contents.
    fn create_at<T>(
        &self,
        change_id: &ChangeIdRef,
        place: Place<'_>,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
        fill: impl FnOnce(&mut Change<'_>) -> Result<T>,
    ) -> Result<T> {
        let (parent_ids, tip) = self.store.query(|txn| {
            let parent_ids = match place {
                Place::ChildOf(parent_ids) => parent_ids.clone(),
                Place::ParentOf(child_id) => NEBTreeSet::try_from_set(txn.change(child_id)?.parents.clone())
                    .ok_or_else(|| format!("{child_id} has no base to create a parent from"))?,
            };
            let tip = txn.tip(parent_ids.nonempty_iter().next().0)?;
            Ok((parent_ids, tip))
        })?;
        let mut ops = vec![ChangeOp::Insert { id: change_id, tip }];
        if let Place::ParentOf(child_id) = place {
            ops.push(ChangeOp::Update(child_id));
        }
        self.store.transact_(allow, &ops, |txn, changes| {
            let (change, children) = changes.split_first_mut().expect("the new change is inserted");
            let child = children.first_mut();
            if let Some(child) = &child
                && child.parents != *parent_ids.as_ref()
            {
                Err(format!(
                    "{change_id} was not created: another command changed the parents of {} at the same time; try again",
                    child.id()
                ))?;
            }
            check_id(txn, change_id)?;
            let (_, rest) = parent_ids.nonempty_iter().next();
            for parent_id in rest {
                change.merge(parent_id, txn.tip(parent_id)?, "create")?;
            }
            let filled = fill(change)?;
            change.set_parents(parent_ids.as_ref());
            change.record(LogAction::AddOwner { owner: owner.clone() });
            match child {
                Some(child) => child.set_parents(&BTreeSet::from([change_id.to_owned()])),
                None => change.check_parents_fixed()?,
            }
            Ok(filled)
        })
    }

    /// Record what the workspace holding `change_id` has on disk at the paths `pathspecs` match,
    /// all when empty, as a new commit on the change, returning it. The commit is titled as the
    /// change is and says nothing more: commits are for the computer, not for reading.
    pub fn commit(
        &self,
        change_id: &ChangeIdRef,
        pathspecs: &[Pathspec],
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<RevisionId> {
        self.store.update(allow, change_id, |txn, change| {
            let workspace = change.checked_out()?;
            change.check_open()?;
            workspace.check_settled()?;
            let tree = workspace.saved_tree(pathspecs)?;
            if tree.0 == txn.repo.find_commit(change.tip)?.tree_id()?.detach() {
                Err(format!("{change_id} has nothing to commit"))?;
            }
            let before = change.conflicted_files()?;
            // The tip is made from the workspace's files, so they stay as they are: only the index moves.
            change.tip = txn.commit(tree, vec![change.tip], name(change_id, change.title.as_deref()))?;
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
    /// landed; children this repository has yet to see, or that a safeguard refuses, are left to fix their own.
    pub fn land(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<Landing> {
        let landing = match self.forge_merge(change_id, allow)? {
            Some(merge) => self.land_through_forge(&merge)?,
            None => Landing::Landed { into: self.land_recording(change_id, allow, true)? },
        };
        if let Landing::Landed { into } = &landing {
            let mut failed = Vec::new();
            for child in self.children(change_id)? {
                if let Err(Error::Failed(error)) = self.fix_parents(&child, &BTreeSet::new()) {
                    failed.push(format!("{child}: {error}"));
                }
            }
            if !failed.is_empty() {
                Err(format!("landed into {into}, but failed to fix the parents of {}", failed.join("; ")))?;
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
        self.store.query(|txn| txn.change(change_id)?.review_left())
    }

    fn land_recording(
        &self,
        change_id: &ChangeIdRef,
        allow: &BTreeSet<SafeguardKind>,
        record: bool,
    ) -> Result<ChangeId> {
        let parent_id = self.store.query(|txn| Ok(txn.change(change_id)?.landing_parent()?.clone()))?;
        let ops = [ChangeOp::Update(change_id), ChangeOp::Update(&parent_id)];
        self.store.transact(allow, &ops, |txn, [child, parent]| {
            child.check_open()?;
            let now = child.landing_parent()?;
            if *now != parent_id {
                Err(format!(
                    "{change_id} was not landed: another command changed its parent from {parent_id} to {now} at the same time; try again to land it into {now}"
                ))?;
            }
            let before = parent.tip;
            let landed = parent.land(child, land_message(child))?;
            let conflicts: BTreeSet<RepoPath> = child.conflicted_files()?.into_iter().chain(landed).collect();
            if !conflicts.is_empty() && parent.is_root() {
                Err(format!("{change_id} would land conflicts in {parent_id}, a root; rebase and resolve first"))?;
            }

            txn.check_owner(change_id)?;
            child.check_parents_fixed()?;
            for safeguard in child.review_safeguards(txn.change(&parent_id)?)? {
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
            // Before review is carried, which is no part of the change as the land left it.
            let bases = child.bases()?;
            child.record(LogAction::Land {
                revision: child.tip,
                bases,
                commit: parent.tip,
                into: Some(parent_id.clone()),
            });
            parent.record(LogAction::Receive { change: change_id.to_owned(), commit: parent.tip });
            // A root has no review to carry into.
            if !parent.is_root() {
                carry_review(child, parent, before)?;
            }
            if !child.permanent {
                child.record(LogAction::Archive { tip: Some(child.tip) });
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
            change.check_open()?;
            let targets = rebase_targets(change, onto)?;
            txn.check_owner(change_id)?;
            change.check_parents_fixed()?;
            if let Some(files) = NEBTreeSet::try_from_set(change.conflicted_files()?) {
                txn.check(Safeguard::Conflicted { files });
            }
            for target in &targets {
                // A parent already merged in brings nothing, conflicts included.
                if txn.is_predecessor(txn.tip(target)?, change.tip)? {
                    continue;
                }
                if let Some(files) = NEBTreeSet::try_from_set(txn.change(target)?.conflicted_files()?) {
                    txn.check(Safeguard::ParentConflicted { parent: txn.named(target)?, files });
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
            if let Some(children) = NEBTreeSet::try_from_set(txn.all_named(&open_children(txn, change_id)?)?) {
                txn.check(Safeguard::OpenChildren { children });
            }
            if change.permanent {
                txn.check(Safeguard::Permanent);
            }
            change.record(LogAction::Archive { tip: Some(change.tip) });
            Ok(())
        })
    }

    /// Open `change_id` again, where its branch is or, if that is gone, on a new one where
    /// archiving left it.
    pub fn unarchive(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        let gone = self.store.query(|txn| match txn.branch(change_id)? {
            Some(_) => Ok(None),
            None => Ok(Some(txn.tip(change_id)?)),
        })?;
        let op = match gone {
            Some(tip) => ChangeOp::Insert { id: change_id, tip },
            None => ChangeOp::Update(change_id),
        };
        self.store.transact(allow, &[op], |_txn, [change]| {
            if !change.archived {
                return Ok(());
            }
            change.record(LogAction::Unarchive);
            change.check_parents_fixed()
        })
    }

    pub fn add_owner(&self, change_id: &ChangeIdRef, owner: &Identity) -> Result<()> {
        self.store.update(&BTreeSet::new(), change_id, |_txn, change| {
            change.record(LogAction::AddOwner { owner: owner.clone() });
            Ok(())
        })
    }

    pub fn remove_owner(
        &self,
        change_id: &ChangeIdRef,
        owner: &Identity,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |_txn, change| {
            let mut owners = change.owners.clone();
            owners.remove(owner);
            change.set_owners(&owners)
        })
    }

    pub fn set_owners(
        &self,
        change_id: &ChangeIdRef,
        owners: &BTreeSet<Identity>,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |_txn, change| change.set_owners(owners))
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
            if change.parents.contains(parent_id) {
                return Ok(());
            }
            change.record(LogAction::AddParent { parent: parent_id.to_owned() });
            check_parents(txn, change)
        })
    }

    pub fn remove_parent(
        &self,
        change_id: &ChangeIdRef,
        parent_id: &ChangeIdRef,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            let before = change.bases()?;
            if !change.parents.contains(parent_id) {
                return Ok(());
            }
            change.record(LogAction::RemoveParent { parent: parent_id.to_owned() });
            if change.bases()? != before {
                txn.check(Safeguard::BaseMoves { removed: nebts![txn.named(parent_id)?] });
            }
            if change.is_root() {
                txn.check(Safeguard::Parentless);
            }
            Ok(())
        })
    }

    /// Make `parent_ids` the parents of `change_id`, refusing what adding or removing them would.
    pub fn set_parents(
        &self,
        change_id: &ChangeIdRef,
        parent_ids: &NEBTreeSet<ChangeId>,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            let parents: BTreeSet<ChangeId> = parent_ids.iter().cloned().collect();
            if change.parents == parents {
                return Ok(());
            }
            let removed = &change.parents - &parents;
            // Adding first tells what removal does to the base from what the new parents do.
            change.set_parents(&(&change.parents | &parents));
            let before = change.bases()?;
            change.set_parents(&parents);
            check_parents(txn, change)?;
            if change.bases()? != before {
                let removed = NEBTreeSet::try_from_set(txn.all_named(&removed)?)
                    .expect("the base moves only by removing parents");
                txn.check(Safeguard::BaseMoves { removed });
            }
            Ok(())
        })
    }

    /// Replace `change_id`'s archived parents with their own and drop those already an ancestor
    /// of another, see `Change::fixed_parents`. A parent archived without landing takes the
    /// base back with it, which refuses unless allowed.
    pub fn fix_parents(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            let before = change.bases()?;
            let fixed = change.fixed_parents()?;
            let unfixed = change.parents.clone();
            change.set_parents(&fixed);
            if change.bases()? != before {
                let removed = NEBTreeSet::try_from_set(txn.all_named(&(&unfixed - &change.parents))?)
                    .expect("fixing moves the base only by removing parents");
                txn.check(Safeguard::BaseMoves { removed });
            }
            Ok(())
        })
    }

    /// Record that this repository's identity has reviewed the files of `at`'s change that
    /// `pathspecs` match up to `head`, by default its tip, returning them. Each pathspec
    /// matches among the files left to review and those marked before, since re-marking a reviewed
    /// file is harmless, and is refused if it matches none. Review of a change as a land left it
    /// is kept with that land, whatever becomes of the change since.
    pub fn mark<'a>(
        &self,
        at: impl Into<ChangeAt<'a>>,
        pathspecs: &[Pathspec],
        head: Option<RevisionId>,
    ) -> Result<BTreeSet<RepoPath>> {
        let at = at.into();
        let change_id = at.change;
        self.store.update(&BTreeSet::new(), change_id, |txn, change| {
            let reviewed = viewed(txn, at)?;
            let land = reviewed.landed_at().map(|landed| landed.commit);
            let revision = head.unwrap_or(reviewed.tip);
            let you = txn.identity()?;
            let left: Vec<ChangedFile> = reviewed.review_diffs(&you, &[])?.into_iter().map(|diff| diff.file).collect();
            let mut files = BTreeSet::new();
            let mut unmatched = Vec::new();
            for pathspec in pathspecs {
                let mut search = pathspec_search(&txn.repo, std::slice::from_ref(pathspec))?;
                let mut included = |path: &RepoPath| search.is_included(path.as_bstr(), Some(false));
                let mut matched = BTreeSet::new();
                matched
                    .extend(left.iter().filter(|file| file.paths().any(&mut included)).map(|file| file.path().clone()));
                matched.extend(
                    reviewed
                        .review
                        .get(&you)
                        .into_iter()
                        .flat_map(BTreeMap::keys)
                        .filter(|path| included(path))
                        .cloned(),
                );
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
            for file in &files {
                change.record(LogAction::Mark { reviewer: you.clone(), file: file.clone(), revision, land });
            }
            Ok(files)
        })
    }

    /// Record that this repository's identity approves `change_id` as a whole, which holds however
    /// the change evolves after, unlike review. Endorsing with files left to review is refused.
    /// An owner's endorsement puts a change up for review by its owners, if by no one before.
    pub fn endorse(&self, change_id: &ChangeIdRef, allow: &BTreeSet<SafeguardKind>) -> Result<()> {
        self.store.update(allow, change_id, |txn, change| {
            let you = txn.identity()?;
            if !change.review_diffs(&you, &[])?.is_empty() {
                txn.check(Safeguard::Unreviewed { reviewers: NEBTreeSet::new(you.clone()) });
            }
            if !change.endorsers.contains(&you) {
                change.record(LogAction::Endorse { endorser: you.clone() });
                if change.reviewing == Reviewing::None && change.owners.contains(&you) {
                    change.record(LogAction::SetReviewing { reviewing: Reviewing::Owners });
                }
                change.open_to_all()?;
            }
            Ok(())
        })
    }

    pub fn unendorse(&self, change_id: &ChangeIdRef) -> Result<()> {
        self.store.update(&BTreeSet::new(), change_id, |txn, change| {
            change.record(LogAction::Unendorse { endorser: txn.identity()? });
            Ok(())
        })
    }

    pub fn set_title(
        &self,
        change_id: &ChangeIdRef,
        title: Option<String>,
        allow: &BTreeSet<SafeguardKind>,
    ) -> Result<()> {
        self.store.update(allow, change_id, |_, change| change.set_title(title))
    }

    /// Set `change_id`'s description; `None` or an empty text clears it.
    /// Line endings are stored as `\n` whatever the platform wrote, so the same text is the same
    /// description everywhere it is compared.
    pub fn set_description(&self, change_id: &ChangeIdRef, description: Option<String>) -> Result<()> {
        let description = description.map(|text| text.replace("\r\n", "\n")).filter(|text| !text.is_empty());
        self.store.update(&BTreeSet::new(), change_id, |_txn, change| {
            change.describe(description);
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
            change.check_open()?;
            txn.check_owner(change_id)?;
            if permanent {
                let mut impermanent = BTreeSet::new();
                for parent_id in &change.parents {
                    let parent = txn.logged(parent_id)?;
                    // A root never lands, so is as permanent as a change gets.
                    if !parent.permanent && !parent.parents.is_empty() {
                        impermanent.insert(txn.named(parent_id)?);
                    }
                }
                if let Some(parents) = NEBTreeSet::try_from_set(impermanent) {
                    txn.check(Safeguard::ImpermanentParents { parents });
                }
            }
            change.record(LogAction::SetPermanent { permanent });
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
            change.record(LogAction::SetReviewing { reviewing });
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
    /// land, whatever has become of the change since, for as many quiet days as the trunk's
    /// config says; the open ones they own whose next step is
    /// theirs to take; and the open ones adding a `CR` that asks them. The changes `viewer` waits
    /// on: every open one they own, since owners are to see those through, whoever they wait on,
    /// and the open ones adding a `CR` they wrote for another to act on. And every change checked
    /// out in this device's workspaces, archived or not, since those are still active here. Each
    /// comes with its ancestors as context. Also how long ago this device last synced, since every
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
        let HomeSections { inbox, outbox, workspaces } = match self.audience {
            // What is in a workspace changes without a ref moving.
            Audience::Here => self.read_home(viewer)?,
            Audience::Elsewhere => self.kept_home(viewer)?,
        };
        Ok(Home { viewer: viewer.clone(), last_sync, inbox, outbox, workspaces })
    }

    /// [`Self::read_home`], kept until what it is read from changes.
    fn kept_home(&self, viewer: &Identity) -> Result<HomeSections> {
        // Before reading, so that a ref moving meanwhile has it read again next time.
        let as_of = self.homes_as_of()?;
        let homes = || self.homes.lock().expect("no holder panics");
        if let Some(sections) =
            Some(homes()).filter(|homes| homes.as_of == as_of).and_then(|homes| homes.sections.get(viewer).cloned())
        {
            return Ok(sections);
        }
        let sections = self.read_home(viewer)?;
        let mut homes = homes();
        if homes.as_of != as_of {
            *homes = Homes { as_of, sections: BTreeMap::new() };
        }
        homes.sections.insert(viewer.clone(), sections.clone());
        Ok(sections)
    }

    fn homes_as_of(&self) -> Result<HomesAsOf> {
        let repo = self.store.repo.to_thread_local();
        let mut refs = Vec::new();
        for prefix in ["refs/heads/", "refs/remotes/origin/", "refs/cabaret/"] {
            for reference in repo.references()?.prefixed(prefix)? {
                let reference = reference?.detach();
                refs.push((reference.name, reference.target));
            }
        }
        Ok((refs, jiff::Timestamp::now().as_second() / (24 * 60 * 60)))
    }

    /// The sections of [`Self::home`].
    fn read_home(&self, viewer: &Identity) -> Result<HomeSections> {
        self.store.query(|txn| {
            let mut changes = BTreeMap::new();
            for id in txn.changes()? {
                changes.insert(id.clone(), txn.change(&id)?);
            }
            // TODO-someday(joel): a next step, the files left to review and a workspace's status are each worked out
            // afresh for every change once any ref moves; keep each by the refs it was read from.
            let quiet = txn.quiet_since()?;
            let mut landed = BTreeMap::new();
            let mut inbox = BTreeMap::new();
            let mut outbox = BTreeMap::new();
            let mut blocked = BTreeSet::new();
            for (id, change) in &changes {
                let owner = change.owners.contains(viewer);
                let pending = owner && !change.archived;
                // Those of a change no longer open went with it, or were dropped.
                let mut crs = if change.archived { Vec::new() } else { crs::added(change)? };
                crs.retain(|cr| cr.kind == CrKind::Now);
                let step = if pending { next_step(txn, id, viewer, &crs)? } else { None };
                if step.as_ref().is_some_and(NextStep::blocked) {
                    blocked.insert(id.clone());
                }
                let reviewing = change.up_for_review_by();
                let asked = match owner {
                    true => reviewing != Reviewing::None,
                    false => reviewing == Reviewing::All,
                };
                let fresh = |land: &Landed| change.last_reviewed(land, viewer) > quiet;
                // Review left on a change stays due after its land, unlike on one archived unlanded,
                // until it has long gone unmade.
                let due = asked && (!change.archived || change.landed_at().is_some_and(fresh));
                let files = if due { NonZeroUsize::new(change.review_diffs(viewer, &[])?.len()) } else { None };
                let asking = crs.iter().filter(|cr| cr.asks(viewer, &change.owners)).count();
                let status = match (step.as_ref().filter(|step| step.awaits(viewer)), files) {
                    (Some(NextStep::Review { .. }) | None, Some(files)) => Some(HomeStatus::Review { files }),
                    (Some(NextStep::Endorse { .. }), _) => Some(HomeStatus::Endorse),
                    (Some(NextStep::FixCrs { .. }), _) => Some(HomeStatus::FixCrs),
                    (Some(step), _) => Some(HomeStatus::Owned { next_step: step.clone() }),
                    (None, None) => (asking > 0).then_some(HomeStatus::FixCrs),
                };
                if let Some(status) = status {
                    let urgency = Some(urgency(change, viewer, &status, &crs)?);
                    let crs = if matches!(status, HomeStatus::FixCrs) { 0 } else { asking };
                    inbox.insert(id.clone().into(), HomeDetail { status: Some(status), crs, urgency });
                }
                for (land, version, files) in landed_left(txn, change, viewer, fresh)? {
                    let key = HomeKey { change: id.clone(), land: Some(land) };
                    landed.insert(key.clone(), version);
                    let status = Some(HomeStatus::Review { files });
                    inbox.insert(key, HomeDetail { status, crs: 0, urgency: Some(Urgency::CatchUp) });
                }
                let awaited = crs.iter().filter(|cr| cr.awaited_by(viewer, &change.owners)).count();
                if pending || awaited > 0 {
                    let status = step.map(|next_step| HomeStatus::Owned { next_step });
                    outbox.insert(id.clone().into(), HomeDetail { status, crs: awaited, urgency: None });
                }
            }
            let checked_out = match self.audience {
                Audience::Elsewhere => None,
                Audience::Here => Some(checked_out(txn, &changes)?),
            };
            Ok(HomeSections {
                inbox: home_graph(&changes, &landed, inbox, &blocked),
                outbox: home_graph(&changes, &landed, outbox, &blocked),
                workspaces: checked_out.map(|checked_out| home_graph(&changes, &landed, checked_out, &blocked)),
            })
        })
    }

    /// Every section of `viewer`'s home, drawn as text.
    pub fn home_text(&self, viewer: &Identity) -> Result<Text> { Text::home(&self.home(viewer)?) }
}

/// Check the parents of `change` once some are added.
fn check_parents<'txn>(txn: &'txn Transaction<'txn>, change: &Change<'txn>) -> Result<()> {
    for parent_id in &change.parents {
        if **parent_id == *change.id() {
            Err(format!("{parent_id} cannot be its own parent"))?;
        }
        if txn.ancestors(parent_id)?.contains(change.id()) {
            Err(format!("{parent_id} descends from {}, so it cannot be its parent", change.id()))?;
        }
    }
    change.check_parents_fixed()?;
    let parents = NEBTreeSet::try_from_set(change.parents.clone()).expect("a parent was just added");
    let (first, rest) = parents.nonempty_iter().next();
    let mut common = txn.ancestors(first)?;
    for parent in rest {
        common = &common & &txn.ancestors(parent)?;
    }
    if common.is_empty() {
        let parents = NEBTreeSet::try_from_set(txn.all_named(&parents)?).expect("there is a parent to name");
        txn.check(Safeguard::NoCommonAncestor { parents });
    }
    Ok(())
}

/// Check the id of a change being created. One an archived change has would take up that one's log.
fn check_id<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<()> {
    // TODO-someday(joel): should an existing unarchived change not fail?
    if txn.logged(change_id)?.archived {
        Err(format!("{change_id} already exists, archived"))?;
    }
    if txn.origin_branch(change_id)?.is_some() {
        Err(format!("{change_id} already exists on origin"))?;
    }
    if change_id.to_string().chars().count() < MIN_CHOSEN_ID {
        txn.check(Safeguard::ShortId { id: change_id.to_owned() });
    }
    Ok(())
}

/// `at` as a whole, over the changes landed in it.
fn overview<'txn>(txn: &'txn Transaction<'txn>, audience: Audience, at: ChangeAt<'_>) -> Result<Overview> {
    let change_id = at.change;
    let change = snapshot(txn, at)?;
    let now = match at.land {
        Some(_) => None,
        None => {
            let workspace = match (audience, &change.workspace) {
                (Audience::Elsewhere, _) => CheckedOut::Hidden,
                (Audience::Here, Some(workspace)) => {
                    CheckedOut::In(txn.workspace(workspace.to_ref())?.path().to_path_buf())
                }
                (Audience::Here, None) => CheckedOut::Nowhere,
            };
            let viewer = txn.identity()?;
            // Those of a change no longer open went with it, or were dropped.
            let current = txn.change(change_id)?;
            let crs = if change.archived { Vec::new() } else { crs::added(current)? };
            let next_step = next_step(txn, change_id, &viewer, &crs)?;
            let left_landed = landed_left(txn, txn.change(change_id)?, &viewer, |_| true)?
                .into_iter()
                .map(|(HomeLand { commit, .. }, landed, files)| {
                    let title = name(change_id, landed.title.as_deref());
                    LeftLanded { land: Land { change: change_id.to_owned(), commit, title }, files }
                })
                .collect();
            let conflicts = if change.archived { BTreeSet::new() } else { current.conflicts()? };
            let behind = behind(txn, change_id)?;
            Some(Standing { workspace, next_step, behind, viewer, left_landed, conflicts, crs })
        }
    };
    Ok(Overview { change, now, lands: viewed(txn, at)?.lands()? })
}

/// The lands of `change` since moved on from whose files `viewer` has yet to finish reviewing, of
/// those `among` holds of, in the order they were made: each with the change as it left it and how
/// many files those are. One that `change` still stands at is not among them, being `change` itself.
fn landed_left<'txn>(
    txn: &'txn Transaction<'txn>,
    change: &Change<'txn>,
    viewer: &Identity,
    among: impl Fn(&Landed) -> bool,
) -> Result<Vec<(HomeLand, Change<'txn>, NonZeroUsize)>> {
    let current = change.landed_at().map(|landed| landed.commit);
    let mut left = Vec::new();
    for (nth, land) in change.lands.iter().enumerate() {
        // Logs of the first format did not hold on to what landed, which can be gone with its branch.
        if Some(land.commit) == current || !among(land) || !txn.repo.has_object(land.revision.0) {
            continue;
        }
        let landed = Change::at_land(txn, change.id(), land.commit)?.expect("the log records the land");
        if let Some(files) = NonZeroUsize::new(landed.review_diffs(viewer, &[])?.len()) {
            left.push((HomeLand { nth, commit: land.commit }, landed, files));
        }
    }
    Ok(left)
}

/// The files `at`'s `view` diffs, restricted to `pathspecs` (all when empty), with the lines of
/// each counted unless they are many.
fn listed_files<'txn>(
    txn: &'txn Transaction<'txn>,
    audience: Audience,
    at: ChangeAt<'_>,
    view: DiffView,
    pathspecs: &[Pathspec],
) -> Result<Vec<(ChangedFile, Option<LineCounts>)>> {
    let diff = view_diff(txn, audience, at, view, pathspecs)?;
    let counted = diff.files.len() <= COUNTED_FILES;
    diff.files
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
        .collect()
}

/// See [`Cabaret::view_diff`].
fn view_diff<'txn>(
    txn: &'txn Transaction<'txn>,
    audience: Audience,
    at: ChangeAt<'_>,
    view: DiffView,
    pathspecs: &[Pathspec],
) -> Result<ViewDiff> {
    let change = viewed(txn, at)?;
    let tip = change.tip;
    let files = match view {
        DiffView::Diff => diffs(&change, pathspecs)?,
        DiffView::Review => change.review_diffs(&txn.identity()?, pathspecs)?,
        DiffView::Workspace if audience == Audience::Elsewhere => Err("workspaces are not shown here")?,
        DiffView::Workspace => {
            let change_id = unlanded(at)?;
            let workspace = change.checked_out()?;
            // One read of the disk, so every file listed is in the saved commit.
            let tree = workspace.saved_tree(pathspecs)?;
            let saved = txn.commit(tree, vec![tip], change_id.as_bstr())?;
            workspace.saved_changes(tree)?.into_iter().map(|file| FileDiff::new(file, tip, saved)).collect()
        }
    };
    Ok(ViewDiff { tip, files: in_reading_order(txn, files)? })
}

/// `body` as a page of `at`. A land has no workspace to show.
fn change_page<'txn>(
    txn: &'txn Transaction<'txn>,
    audience: Audience,
    at: ChangeAt<'_>,
    body: ChangeBody,
) -> Result<ChangePage> {
    let change = viewed(txn, at)?;
    let workspace = match (audience, at.land) {
        (Audience::Elsewhere, _) | (_, Some(_)) => CheckedOut::Hidden,
        (Audience::Here, None) => match change.workspace()? {
            Some(workspace) => CheckedOut::In(txn.workspace(workspace.to_ref())?.changed_files(&[])?.len()),
            None => CheckedOut::Nowhere,
        },
    };
    let counts = TabCounts {
        diff: change.changed_files(&[])?.len(),
        review: change.review_diffs(&txn.identity()?, &[])?.len(),
        workspace,
    };
    Ok(ChangePage {
        id: at.change.to_owned(),
        land: at.land,
        title: change.title.clone(),
        tip: change.tip,
        counts,
        body,
    })
}

/// What each of `changes` checked out in one of this device's workspaces is to be found as there.
fn checked_out<'txn, V>(
    txn: &'txn Transaction<'txn>,
    changes: &BTreeMap<ChangeId, V>,
) -> Result<BTreeMap<HomeKey, HomeDetail>> {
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
            checked_out.insert(id.clone().into(), HomeStatus::Workspace { path, state }.into());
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

/// What stands between a change adding `crs` and landing; `None` for one that cannot land: an
/// archived one, or a root.
fn next_step<'txn>(
    txn: &'txn Transaction<'txn>,
    change_id: &ChangeIdRef,
    viewer: &Identity,
    crs: &[Cr],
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

    // Work towards landing, all of which is to be of what everyone else has
    if let Some(origin) = txn.origin_branch(change_id)?
        && !txn.is_predecessor(origin, change.tip)?
    {
        return Ok(Some(NextStep::Sync));
    }
    if change.changed_files(&[])?.is_empty() {
        return Ok(Some(NextStep::AddCode));
    }
    let mut unreviewed = change.unreviewed()?;
    let awaited = !unreviewed.is_empty();
    match change.reviewing {
        Reviewing::None => unreviewed.clear(),
        Reviewing::Owners => unreviewed.retain(|reviewer| change.owners.contains(reviewer)),
        Reviewing::All => {}
    }
    let crs: Vec<&Cr> = crs.iter().filter(|cr| cr.kind == CrKind::Now).collect();
    if !crs.is_empty() {
        let asked: BTreeSet<Identity> = crs.iter().flat_map(|cr| cr.asked_of(&change.owners)).cloned().collect();
        // What `viewer` has to review need not wait on others to fix theirs.
        if asked.contains(viewer) || !unreviewed.contains(viewer) {
            return Ok(Some(NextStep::FixCrs { asked }));
        }
    }
    if change.reviewing == Reviewing::Owners
        && unreviewed.is_empty()
        && change.unendorsed().is_empty()
        && change.owners.len() < change.config()?.minimum_owners.get()
    {
        return Ok(Some(NextStep::AddOwners));
    }
    // Parents keep moving, so catching up with them waits behind what `viewer` has to do
    // themselves, but goes ahead of waiting on others, who are then spared reviewing twice.
    let catch_up = || catching_up(change);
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
        // One that others are on waits for them to land in it.
        _ => NextStep::LandParents {
            parents: NEBTreeSet::try_from_set(txn.maximal_changes(&change.parents)?)
                .expect("some parent is on no other"),
        },
    }))
}

/// How soon `viewer` should act on `change`, which adds `crs` and is in their inbox for `status`.
fn urgency(change: &Change<'_>, viewer: &Identity, status: &HomeStatus, crs: &[Cr]) -> Result<Urgency> {
    // One they left themselves keeps nobody waiting.
    let own = |cr: &Cr| cr.author.as_ref().is_some_and(|author| author.contains(viewer));
    if crs.iter().any(|cr| cr.asks(viewer, &change.owners) && !own(cr)) {
        return Ok(Urgency::Asked);
    }
    match status {
        HomeStatus::Owned { next_step } if next_step.blocked() => return Ok(Urgency::Broken),
        HomeStatus::Owned { .. } | HomeStatus::FixCrs => return Ok(Urgency::Chore),
        HomeStatus::Workspace { .. } => unreachable!("workspaces have a section of their own"),
        HomeStatus::Review { .. } | HomeStatus::Endorse => {}
    }
    if change.archived {
        return Ok(Urgency::CatchUp);
    }
    let mut awaited = change.unreviewed()?;
    awaited.extend(change.unendorsed());
    if !awaited.contains(viewer) {
        return Ok(Urgency::CatchUp);
    }
    awaited.extend(crs.iter().flat_map(|cr| cr.asked_of(&change.owners)).cloned());
    Ok(if awaited.len() == 1 { Urgency::Sole } else { Urgency::Shared })
}

/// The parents of `change_id` that have moved on since it last took them in, none once archived.
fn behind<'txn>(txn: &'txn Transaction<'txn>, change_id: &ChangeIdRef) -> Result<BTreeSet<ChangeId>> {
    let change = txn.change(change_id)?;
    if change.archived { Ok(BTreeSet::new()) } else { stale(change) }
}

/// Those of `change`'s parents whose tip it has yet to take in.
fn stale(change: &Change<'_>) -> Result<BTreeSet<ChangeId>> {
    let txn = change.txn();
    let mut stale = BTreeSet::new();
    for parent in &change.parents {
        if !txn.is_predecessor(txn.tip(parent)?, change.tip)? {
            stale.insert(parent.clone());
        }
    }
    Ok(stale)
}

/// The step that brings `change` up to date with its parents that have moved on, if any have.
fn catching_up(change: &Change<'_>) -> Result<Option<NextStep>> {
    let stale = stale(change)?;
    let mut conflicted = BTreeSet::new();
    for parent in &stale {
        if !change.txn().change(parent)?.conflicted_files()?.is_empty() {
            conflicted.insert(parent.clone());
        }
    }
    Ok(NEBTreeSet::try_from_set(conflicted)
        .map(|parents| NextStep::ResolveParentConflicts { parents })
        .or_else(|| NEBTreeSet::try_from_set(stale).map(|parents| NextStep::Rebase { parents })))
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

pub(crate) fn sides(txn: &Transaction<'_>, diff: &FileDiff) -> Result<(Option<FileVersion>, Option<FileVersion>)> {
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

/// The files `change` changes from its base to its tip, restricted to `pathspecs` (all when
/// empty), with the revisions holding both sides of each.
pub(crate) fn diffs(change: &Change<'_>, pathspecs: &[Pathspec]) -> Result<Vec<FileDiff>> {
    let base = change.base()?;
    let files = change.changed_files(pathspecs)?;
    Ok(files.into_iter().map(|file| FileDiff::new(file, base, change.tip)).collect())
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

/// `selected`, each with what its section says of it, and their ancestors within `changes`; those
/// that a land since moved on from left are read from `landed`. An archived change hangs off what
/// it landed into. Those in `blocked` are drawn as such.
fn home_graph<'txn>(
    changes: &BTreeMap<ChangeId, &Change<'txn>>,
    landed: &BTreeMap<HomeKey, Change<'txn>>,
    mut selected: BTreeMap<HomeKey, HomeDetail>,
    blocked: &BTreeSet<ChangeId>,
) -> HomeGraph {
    let mut nodes = BTreeMap::new();
    let mut frontier: VecDeque<HomeKey> = selected.keys().cloned().collect();
    while let Some(key) = frontier.pop_front() {
        if nodes.contains_key(&key) {
            continue;
        }
        let change = landed.get(&key).unwrap_or_else(|| changes[&key.change]);
        let parents: BTreeSet<HomeKey> =
            change.parents.iter().filter(|id| changes.contains_key(*id)).cloned().map(HomeKey::from).collect();
        frontier.extend(parents.iter().cloned());
        let node = HomeNode {
            title: change.title.clone(),
            detail: selected.remove(&key),
            archived: change.archived,
            blocked: key.land.is_none() && blocked.contains(&key.change),
            parents,
        };
        nodes.insert(key, node);
    }
    HomeGraph { nodes }
}
