//! The core as a Node add-on, for the VS Code extension.

#![cfg(feature = "napi")]
// The napi boundary requires owned values for JS primitives.
#![allow(clippy::needless_pass_by_value)]

use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::Arc,
};

use cabaret_html::{action::Submission, command::Host, markup, render, view::View};
use cabaret_lib::{
    Actor, Cabaret, ChangeAt, ChangeId, ChangeIdRef, ChangeSnapshot, ChangedFile, Cr, CrKind, DiffView, Error,
    Identity, Landing, PageFormat, Pathspec, Rebase, RepoPath, Result, Reviewing, RevisionId, Roles, Route,
    SyncInterval, Text, ViewDiff, WorkspaceId, safeguard::SafeguardKind,
};
use napi::bindgen_prelude::{Either, spawn_blocking};
use napi_derive::napi;
use nonempty_collections::NEBTreeSet;

/// Transaction locks are tempfiles, so a host exiting mid-transaction, as an extension host does
/// on reload, would leave them held. The cleanup is the signal-safe one, as other threads may
/// still be running.
#[napi_derive::module_init]
fn remove_locks_on_exit() {
    extern "C" fn remove_locks() { gix::tempfile::registry::cleanup_tempfiles_signal_safe() }
    // SAFETY: `remove_locks` is a plain function that never unwinds.
    let registered = unsafe { libc::atexit(remove_locks) };
    assert_eq!(registered, 0, "atexit registration failed");
}

/// How the workspace a [`Cabaret`] was opened in, if any, reaches a change's files. Each
/// `dedicated` says whether the workspace named is its change's own rather than one to switch
/// between changes; see [`Cabaret::workspace_is_dedicated`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[napi(discriminant = "kind", object_from_js = false)]
pub enum Placement {
    /// The change is checked out here.
    Here { workspace: WorkspaceId, dedicated: bool },
    /// The change is checked out in another workspace.
    Elsewhere { workspace: WorkspaceId, path: String, dedicated: bool },
    /// The change is checked out nowhere. `switchable` when this instance was opened in a
    /// workspace that is not dedicated, and so could check the change out.
    Nowhere { switchable: bool },
}

fn placement(cabaret: &Cabaret, change: &ChangeIdRef) -> Result<Placement> {
    let current = cabaret.workspace_current()?;
    let Some(workspace) = cabaret.workspace_holding(change)? else {
        let switchable = match current {
            Some(current) => !cabaret.workspace_is_dedicated(current.to_ref())?,
            None => false,
        };
        return Ok(Placement::Nowhere { switchable });
    };
    let dedicated = cabaret.workspace_is_dedicated(workspace.to_ref())?;
    Ok(if current.as_ref() == Some(&workspace) {
        Placement::Here { workspace, dedicated }
    } else {
        Placement::Elsewhere { path: path_string(cabaret.workspace_path(workspace.to_ref())?)?, workspace, dedicated }
    })
}

/// A [`cabaret_lib::safeguard::Safeguard`] as a frontend presents it.
#[napi(object, object_from_js = false)]
pub struct Safeguard {
    pub kind: SafeguardKind,
    pub message: String,
}

/// The safeguards that refused an action.
#[napi(object, object_from_js = false)]
pub struct Refused {
    pub safeguards: Vec<Safeguard>,
}

/// A [`Cr`] as an editor places it.
#[napi(object, object_from_js = false)]
pub struct PlacedCr {
    pub path: RepoPath,
    /// Counted from zero, as are `start` and `end`, which its marker spans on the line.
    pub line: u32,
    pub start: u32,
    pub end: u32,
    pub text: String,
    pub kind: CrKind,
    /// Whether it asks git's user.email to act.
    pub asks_you: bool,
}

/// `crs` of the change `at`, whose owners a bare one asks; of no change, it asks nobody.
fn placed(cabaret: &Cabaret, at: Option<ChangeAt<'_>>, crs: Vec<Cr>) -> Result<Vec<PlacedCr>> {
    let you = cabaret.identity()?;
    let owners = at.map(|at| cabaret.snapshot(at)).transpose()?.map_or_default(|change| change.owners);
    let place = |cr: Cr| {
        let asks_you = cr.asks(&you, &owners);
        let Cr { path, line, marker, text, kind, .. } = cr;
        PlacedCr { path, line: line - 1, start: marker.start, end: marker.end, text, kind, asks_you }
    };
    Ok(crs.into_iter().map(place).collect())
}

/// The style of HTML pages, in colors of its own for an editor to replace.
#[napi]
pub const PAGE_STYLE: &str = cabaret_html::STYLE;

/// The script giving HTML pages their keys.
#[napi]
pub const PAGE_KEYS: &str = cabaret_html::KEYS;

/// Where a link on an HTML page leads.
#[napi(discriminant = "kind", object_from_js = false)]
pub enum Link {
    Page {
        route: Route,
    },
    /// To the diffs of `paths` among the files `change`'s `view` diffs, all of them when empty.
    Diff {
        change: ChangeId,
        land: Option<RevisionId>,
        view: DiffView,
        paths: Vec<RepoPath>,
    },
    /// To the diffs of every file under `folder` among those `change`'s `view` diffs.
    Folder {
        change: ChangeId,
        land: Option<RevisionId>,
        view: DiffView,
        folder: RepoPath,
    },
    /// To the line numbered `line`, from one, of the file `change` has at `path`.
    Line {
        change: ChangeId,
        path: RepoPath,
        line: u32,
    },
}

fn view(href: &str) -> Result<View> { Ok(View::from_href(href).ok_or_else(|| format!("no page is at {href}"))?) }

#[napi]
pub fn parse_link(href: String) -> napi::Result<Link> {
    let view = view(&href)?;
    Ok(match (view.route(), view) {
        (_, View::Diff { change, land, view, paths }) => Link::Diff { change, land, view, paths },
        (_, View::Folder { change, land, view, folder }) => Link::Folder { change, land, view, folder },
        (_, View::Line { change, path, line }) => Link::Line { change, path, line },
        (Some(route), View::Page(_) | View::Edit { .. }) => Link::Page { route },
        (None, View::Page(_) | View::Edit { .. }) => unreachable!("only diffs, folders and lines show no page"),
        (_, View::Ask(_)) => {
            Err(napi::Error::from_reason(format!("{href} is for browsers, as editors ask themselves")))?
        }
    })
}

/// The link to `route`'s page.
#[napi]
pub fn page_link(route: Route) -> String { View::Page(route).href() }

/// A page, and what its tab is called.
#[napi(object, object_from_js = false)]
pub struct HtmlPage {
    pub title: String,
    pub html: String,
}

/// What a form on an HTML page did, and the link to return to.
#[napi(object, object_from_js = false)]
pub struct Acted {
    pub report: String,
    pub back: String,
}

/// Refusals as a value to present, other failures as the errors they are.
fn attempt<T>(result: Result<T>) -> Result<Either<T, Refused>> {
    match result {
        Ok(done) => Ok(Either::A(done)),
        Err(Error::Refused(refused)) => {
            let present = |safeguard: cabaret_lib::safeguard::Safeguard| Safeguard {
                kind: SafeguardKind::from(&safeguard),
                message: safeguard.to_string(),
            };
            Ok(Either::B(Refused { safeguards: refused.into_iter().map(present).collect() }))
        }
        Err(error) => Err(error),
    }
}

fn path_string(path: PathBuf) -> Result<String> {
    path.into_os_string().into_string().map_err(|path| format!("{} is not UTF-8", PathBuf::from(path).display()).into())
}

#[napi(js_name = "Cabaret")]
pub struct CabaretJs {
    cabaret: Arc<Cabaret>,
}

impl CabaretJs {
    /// Runs `f` off the JS thread; gix work blocks on I/O and object decoding.
    async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Cabaret) -> Result<T> + Send + 'static,
    ) -> napi::Result<T> {
        let cabaret = Arc::clone(&self.cabaret);
        let result = spawn_blocking(move || f(&cabaret)).await;
        Ok(result.map_err(|panic| napi::Error::from_reason(panic.to_string()))??)
    }
}

#[napi]
impl CabaretJs {
    #[napi(constructor)]
    pub fn new(dir: String) -> napi::Result<Self> { Ok(Self { cabaret: Arc::new(Cabaret::open(&dir)?) }) }

    /// The same repository as `viewer` sees it, which refuses to change anything.
    #[napi]
    pub fn viewed_by(&self, viewer: String) -> napi::Result<Self> {
        let viewer = viewer.parse::<Identity>()?;
        Ok(Self { cabaret: Arc::new(self.cabaret.acting_as(Actor::Viewer(viewer))) })
    }

    /// Everyone who owns, endorsed or reviewed a change.
    #[napi]
    pub async fn people(&self) -> napi::Result<BTreeSet<Identity>> { self.blocking(Cabaret::people).await }

    #[napi]
    pub async fn changes(&self) -> napi::Result<Vec<ChangeId>> {
        Ok(self.blocking(Cabaret::changes).await?.into_iter().collect())
    }

    /// The title of every change that has one, by change id.
    #[napi]
    pub async fn titles(&self) -> napi::Result<HashMap<String, String>> {
        let titles = self.blocking(Cabaret::titles).await?;
        Ok(titles.into_iter().map(|(change, title)| (change.to_string(), title)).collect())
    }

    /// What to call `change` in a sentence: its title, quoted, or its id when it has none.
    #[napi]
    pub async fn called(&self, change: ChangeId) -> napi::Result<String> {
        self.blocking(move |cabaret| cabaret.called(&change)).await
    }

    #[napi]
    pub async fn current_change(&self) -> napi::Result<Option<ChangeId>> {
        self.blocking(Cabaret::current_change).await
    }

    /// The `CR`s that what is saved in this workspace adds to its change, committed or not.
    #[napi]
    pub async fn workspace_crs(&self) -> napi::Result<Vec<PlacedCr>> {
        self.blocking(|cabaret| {
            let Some(change) = cabaret.current_change()? else { return Ok(Vec::new()) };
            placed(cabaret, Some(ChangeAt { change: &change, land: None }), cabaret.saved_crs(&change)?)
        })
        .await
    }

    /// Every `CR` in `text`, that of the file at `path` in `change`, as the land that the commit
    /// `land` made left it when given, or in the change checked out here when neither is; whether
    /// or not the change adds it.
    #[napi]
    pub async fn text_crs(
        &self,
        path: RepoPath,
        text: String,
        change: Option<ChangeId>,
        land: Option<RevisionId>,
    ) -> napi::Result<Vec<PlacedCr>> {
        self.blocking(move |cabaret| {
            let change = match change {
                Some(change) => Some(change),
                None => cabaret.current_change()?,
            };
            let at = change.as_deref().map(|change| ChangeAt { change, land });
            let crs = match at {
                Some(at) => cabaret.text_crs(at, &path, &text)?,
                None => Cr::all(&path, text.as_bytes(), &Roles::default()),
            };
            placed(cabaret, at, crs)
        })
        .await
    }

    /// Git's user.email, as which this acts, or whoever it views as.
    #[napi]
    pub async fn identity(&self) -> napi::Result<Identity> { self.blocking(Cabaret::identity).await }

    #[napi]
    pub async fn trunk(&self) -> napi::Result<ChangeId> { self.blocking(Cabaret::trunk).await }

    #[napi]
    pub async fn change(&self, id: ChangeId) -> napi::Result<ChangeSnapshot> {
        self.blocking(move |cabaret| cabaret.snapshot(&id)).await
    }

    #[napi]
    pub async fn children(&self, change: ChangeId) -> napi::Result<BTreeSet<ChangeId>> {
        self.blocking(move |cabaret| cabaret.children(&change)).await
    }

    /// The page `route` names drawn as text, as this instance's identity sees it.
    #[napi]
    pub async fn page(&self, route: Route) -> napi::Result<Text> {
        self.blocking(move |cabaret| cabaret.page_text(&route)).await
    }

    /// How git config asks for pages to be shown.
    #[napi(ts_return_type = "'html' | 'text'")]
    pub fn page_format(&self) -> napi::Result<String> {
        Ok(self.cabaret.config::<PageFormat>()?.unwrap_or_default().to_string())
    }

    /// The page `link` leads to as HTML, as this instance's identity sees it. A failure is shown in
    /// its place.
    #[napi]
    pub async fn html_page(&self, link: String) -> napi::Result<HtmlPage> {
        self.blocking(move |cabaret| {
            let view = view(&link)?;
            let page = view
                .title(cabaret)
                .and_then(|title| Ok(HtmlPage { title, html: render::page(cabaret, &view, Host::Editor)? }));
            Ok(page.unwrap_or_else(|error| HtmlPage {
                title: "Unavailable".to_owned(),
                html: markup::message(&format!("unavailable ({error:?})")),
            }))
        })
        .await
    }

    /// Do what the form that posts `body` asks, with the safeguards in `allow` allowed.
    #[napi]
    pub async fn act(&self, body: String, allow: BTreeSet<SafeguardKind>) -> napi::Result<Either<Acted, Refused>> {
        self.blocking(move |cabaret| {
            let Submission { action, back, .. } = Submission::parse(&body).ok_or("no form posts that")?;
            attempt(
                action
                    .perform(cabaret, &allow)
                    .map(|done| Acted { back: done.next(&back).href(), report: done.report }),
            )
        })
        .await
    }

    /// The files `change`'s `view` diffs, of the change as the land that the commit `land` made
    /// left it when given; for review, those git's user.email has left to read.
    #[napi]
    pub async fn view_files(
        &self,
        change: ChangeId,
        view: DiffView,
        land: Option<RevisionId>,
    ) -> napi::Result<Vec<ChangedFile>> {
        self.blocking(move |cabaret| cabaret.view_files(ChangeAt { change: &change, land }, view, &[])).await
    }

    /// The text of `path` at `revision_id`, or `None` when no file is there.
    // TODO-someday(joel): binary files
    #[napi]
    pub async fn blob(&self, revision_id: RevisionId, path: RepoPath) -> napi::Result<Option<String>> {
        self.blocking(move |cabaret| match cabaret.blob(revision_id, &path)? {
            Some(version) => Ok(Some(String::from_utf8(version.data.into())?)),
            None => Ok(None),
        })
        .await
    }

    /// The files `change`'s `view` diffs among `paths`, with the revisions holding both sides of
    /// each, of the change as the land that the commit `land` made left it when given; for
    /// review, those git's user.email has left to read.
    #[napi]
    pub async fn view_diff(
        &self,
        change: ChangeId,
        view: DiffView,
        paths: Vec<RepoPath>,
        land: Option<RevisionId>,
    ) -> napi::Result<ViewDiff> {
        let pathspecs: Vec<Pathspec> = paths.iter().map(Pathspec::literal).collect();
        self.blocking(move |cabaret| cabaret.view_diff(ChangeAt { change: &change, land }, view, &pathspecs)).await
    }

    /// Create a workspace holding `change` at the default location, returning its path.
    #[napi]
    pub async fn workspace_add(&self, change: ChangeId) -> napi::Result<String> {
        self.blocking(move |cabaret| path_string(cabaret.workspace_add(&change, None)?)).await
    }

    #[napi]
    pub async fn workspace_remove(
        &self,
        change: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.workspace_remove(cabaret.workspace_of(&change)?.to_ref(), &allow)))
            .await
    }

    /// Seconds between background syncs with origin, or `None` for never.
    #[napi]
    pub fn sync_interval(&self) -> napi::Result<Option<u32>> {
        Ok(match self.cabaret.config::<SyncInterval>()?.unwrap_or_default() {
            SyncInterval::Never => None,
            SyncInterval::Seconds(seconds) => Some(seconds.get()),
        })
    }

    #[napi]
    pub fn has_origin(&self) -> bool { self.cabaret.has_origin() }

    // TODO-someday(joel): show the editor which branches sync kept apart from origin's
    #[napi]
    // TODO-someday(joel): say what the sync left apart and found squashed, which the CLI prints.
    pub async fn sync(&self) -> napi::Result<()> { self.blocking(|cabaret| cabaret.sync().map(drop)).await }

    #[napi]
    pub fn common_dir(&self) -> napi::Result<String> { Ok(path_string(self.cabaret.common_dir())?) }

    #[napi]
    pub async fn placement(&self, change: ChangeId) -> napi::Result<Placement> {
        self.blocking(move |cabaret| placement(cabaret, &change)).await
    }

    /// Check `change` out in the workspace this instance was opened in.
    #[napi]
    pub async fn workspace_switch(
        &self,
        change: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| {
            let current = cabaret.workspace_current()?.ok_or("not opened inside a workspace")?;
            attempt(cabaret.workspace_switch(current.to_ref(), &change, &allow))
        })
        .await
    }

    /// Commit `files` of `change`'s workspace diff, or all of it when empty. Both sides of a
    /// rename go, so the move is committed rather than a copy.
    #[napi]
    pub async fn commit(
        &self,
        change: ChangeId,
        files: Vec<ChangedFile>,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<RevisionId, Refused>> {
        let pathspecs: Vec<Pathspec> = files.iter().flat_map(ChangedFile::paths).map(Pathspec::literal).collect();
        self.blocking(move |cabaret| attempt(cabaret.commit(&change, &pathspecs, &allow))).await
    }

    /// Discard `files` of `change`'s workspace diff, or all of it when empty. Both sides of a
    /// rename go, so the moved file returns to where it was.
    #[napi]
    pub async fn discard(&self, change: ChangeId, files: Vec<ChangedFile>) -> napi::Result<()> {
        let pathspecs: Vec<Pathspec> = files.iter().flat_map(ChangedFile::paths).map(Pathspec::literal).collect();
        self.blocking(move |cabaret| cabaret.discard(&change, &pathspecs)).await
    }

    /// Create a change titled `title` on `parent`, owned by git's user.email, returning its id:
    /// `id`, or a generated one when none is called for.
    #[napi]
    pub async fn create(
        &self,
        title: String,
        parent: ChangeId,
        allow: BTreeSet<SafeguardKind>,
        id: Option<ChangeId>,
    ) -> napi::Result<Either<ChangeId, Refused>> {
        self.blocking(move |cabaret| {
            let id = id.map_or_else(|| cabaret.generate_id(), Ok)?;
            let parents = NEBTreeSet::new(parent);
            attempt(cabaret.create(&id, &title, &parents, &cabaret.identity()?, &allow).map(|()| id))
        })
        .await
    }

    /// Create a change titled `title` as a parent of `child`, owned by git's user.email, returning its id.
    #[napi]
    pub async fn create_parent(
        &self,
        title: String,
        child: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<ChangeId, Refused>> {
        self.blocking(move |cabaret| {
            let id = cabaret.generate_id()?;
            attempt(cabaret.create_parent(&id, &title, &child, &cabaret.identity()?, &allow).map(|()| id))
        })
        .await
    }

    #[napi]
    pub async fn add_owner(&self, change: ChangeId, owner: Identity) -> napi::Result<()> {
        self.blocking(move |cabaret| cabaret.add_owner(&change, &owner)).await
    }

    #[napi]
    pub async fn remove_owner(
        &self,
        change: ChangeId,
        owner: Identity,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.remove_owner(&change, &owner, &allow))).await
    }

    #[napi]
    pub async fn add_parent(
        &self,
        change: ChangeId,
        parent: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.add_parent(&change, &parent, &allow))).await
    }

    #[napi]
    pub async fn remove_parent(
        &self,
        change: ChangeId,
        parent: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.remove_parent(&change, &parent, &allow))).await
    }

    #[napi]
    pub async fn fix_parents(
        &self,
        change: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.fix_parents(&change, &allow))).await
    }

    /// Record that git's user.email has reviewed `files` of `change` up to `head`, defaulting to
    /// its tip: of the change as it now is, or as the land that the commit `land` made left it.
    #[napi]
    pub async fn mark(
        &self,
        change: ChangeId,
        files: Vec<RepoPath>,
        head: Option<RevisionId>,
        land: Option<RevisionId>,
    ) -> napi::Result<()> {
        let pathspecs: Vec<Pathspec> = files.iter().map(Pathspec::literal).collect();
        self.blocking(move |cabaret| cabaret.mark(ChangeAt { change: &change, land }, &pathspecs, head).map(drop)).await
    }

    #[napi]
    pub async fn endorse(&self, change: ChangeId, allow: BTreeSet<SafeguardKind>) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.endorse(&change, &allow))).await
    }

    #[napi]
    pub async fn unendorse(&self, change: ChangeId) -> napi::Result<()> {
        self.blocking(move |cabaret| cabaret.unendorse(&change)).await
    }

    #[napi]
    pub async fn widen_reviewing(
        &self,
        change: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<Reviewing, Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.widen_reviewing(&change, &allow))).await
    }

    #[napi]
    pub async fn set_title(
        &self,
        change: ChangeId,
        title: Option<String>,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.set_title(&change, title, &allow))).await
    }

    #[napi]
    pub async fn set_description(&self, change: ChangeId, description: Option<String>) -> napi::Result<()> {
        self.blocking(move |cabaret| cabaret.set_description(&change, description)).await
    }

    #[napi]
    pub async fn parents_first(&self, changes: BTreeSet<ChangeId>) -> napi::Result<Vec<ChangeId>> {
        self.blocking(move |cabaret| cabaret.parents_first(changes)).await
    }

    #[napi]
    pub async fn next_to_land(&self, changes: BTreeSet<ChangeId>) -> napi::Result<ChangeId> {
        self.blocking(move |cabaret| {
            cabaret.next_to_land(&NEBTreeSet::try_from_set(changes).ok_or("there are no changes to land")?)
        })
        .await
    }

    #[napi]
    pub async fn land(
        &self,
        change: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<Landing, Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.land(&change, &allow))).await
    }

    #[napi]
    pub async fn archive(&self, change: ChangeId, allow: BTreeSet<SafeguardKind>) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.archive(&change, &allow))).await
    }

    #[napi]
    pub async fn unarchive(
        &self,
        change: ChangeId,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<(), Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.unarchive(&change, &allow))).await
    }

    #[napi]
    pub async fn rebase(
        &self,
        change: ChangeId,
        onto: Option<ChangeId>,
        allow: BTreeSet<SafeguardKind>,
    ) -> napi::Result<Either<Rebase, Refused>> {
        self.blocking(move |cabaret| attempt(cabaret.rebase(&change, onto.as_deref(), &allow))).await
    }
}
