//! The core as a Node add-on, for the VS Code extension.

#![cfg(feature = "napi")]
// The napi boundary requires owned values for JS primitives.
#![allow(clippy::needless_pass_by_value)]

use std::{path::PathBuf, sync::Arc};

use cabaret_api::Failure;
use cabaret_lib::{
    Actor, Cabaret, ChangeId, ChangeIdRef, Cr, CrKind, Error, Identity, RepoPath, Result, Roles, SyncInterval,
};
use napi::bindgen_prelude::spawn_blocking;
use napi_derive::napi;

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

/// Where a change is checked out.
#[napi(object, object_from_js = false)]
pub struct CheckedOut {
    pub path: String,
    /// Whether that is the workspace this was opened in.
    pub here: bool,
}

/// A [`Cr`] as an editor places it.
#[napi(object, object_from_js = false)]
pub struct PlacedCr {
    pub path: String,
    /// Counted from zero, as are `start` and `end`, which its marker spans on the line.
    pub line: u32,
    pub start: u32,
    pub end: u32,
    pub text: String,
    #[napi(ts_type = "\"now\" | \"soon\" | \"someday\"")]
    pub kind: &'static str,
    /// Whether it asks git's user.email to act.
    pub asks_you: bool,
}

/// `crs` of `change`, whose owners a bare one asks; of no change, it asks nobody.
fn placed(cabaret: &Cabaret, change: Option<&ChangeIdRef>, crs: Vec<Cr>) -> Result<Vec<PlacedCr>> {
    let you = cabaret.identity()?;
    let owners = change.map(|change| cabaret.snapshot(change)).transpose()?.map_or_default(|change| change.owners);
    let place = |cr: Cr| {
        let asks_you = cr.asks(&you, &owners);
        let Cr { path, line, marker, text, kind, .. } = cr;
        let kind = match kind {
            CrKind::Now => "now",
            CrKind::Soon => "soon",
            CrKind::Someday => "someday",
        };
        PlacedCr { path: path.to_string(), line: line - 1, start: marker.start, end: marker.end, text, kind, asks_you }
    };
    Ok(crs.into_iter().map(place).collect())
}

fn thrown(error: Error) -> napi::Error { napi::Error::from_reason(format!("{error:?}")) }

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
        result.map_err(|panic| napi::Error::from_reason(panic.to_string()))?.map_err(thrown)
    }
}

#[napi]
impl CabaretJs {
    #[napi(constructor)]
    pub fn new(dir: String) -> napi::Result<Self> {
        Ok(Self { cabaret: Arc::new(Cabaret::open(&dir).map_err(thrown)?) })
    }

    #[napi]
    pub async fn current_change(&self) -> napi::Result<Option<String>> {
        self.blocking(|cabaret| Ok(cabaret.current_change()?.map(|change| change.to_string()))).await
    }

    #[napi]
    pub async fn checked_out(&self, change: String) -> napi::Result<Option<CheckedOut>> {
        self.blocking(move |cabaret| {
            let Some(workspace) = cabaret.workspace_holding(&change.parse::<ChangeId>()?)? else { return Ok(None) };
            let here = cabaret.workspace_current()?.as_ref() == Some(&workspace);
            Ok(Some(CheckedOut { path: path_string(cabaret.workspace_path(workspace.to_ref())?)?, here }))
        })
        .await
    }

    /// The `CR`s that what is saved in this workspace adds to its change, committed or not.
    #[napi]
    pub async fn workspace_crs(&self) -> napi::Result<Vec<PlacedCr>> {
        self.blocking(|cabaret| {
            let Some(change) = cabaret.current_change()? else { return Ok(Vec::new()) };
            placed(cabaret, Some(&change), cabaret.saved_crs(&change)?)
        })
        .await
    }

    /// Every `CR` in `text`, that of the file at `path` in the change checked out here, whether or
    /// not the change adds it.
    #[napi]
    pub async fn text_crs(&self, path: String, text: String) -> napi::Result<Vec<PlacedCr>> {
        self.blocking(move |cabaret| {
            let path = path.parse::<RepoPath>()?;
            let change = cabaret.current_change()?;
            let crs = match &change {
                Some(change) => cabaret.text_crs(change, &path, &text)?,
                None => Cr::all(&path, text.as_bytes(), &Roles::default()),
            };
            placed(cabaret, change.as_deref(), crs)
        })
        .await
    }

    /// Answer the call `name` the UI makes with `body`, both JSON, as `viewer` sees things when given.
    #[napi]
    pub async fn call(&self, name: String, body: String, viewer: Option<String>) -> napi::Result<String> {
        self.blocking(move |cabaret| {
            let viewer = viewer.map(|viewer| viewer.parse::<Identity>()).transpose()?;
            let theirs = viewer.map(|viewer| cabaret.acting_as(Actor::Viewer(viewer)));
            match cabaret_api::answer_here(theirs.as_ref().unwrap_or(cabaret), &name, &body) {
                Ok(answer) => Ok(answer.json),
                Err(Failure::Malformed(why)) => Err(format!("{name}: {why}").into()),
                Err(Failure::Failed(error)) => Err(error),
            }
        })
        .await
    }

    /// Seconds between background syncs with origin, or `None` for never.
    #[napi]
    pub fn sync_interval(&self) -> napi::Result<Option<u32>> {
        Ok(match self.cabaret.config::<SyncInterval>().map_err(thrown)?.unwrap_or_default() {
            SyncInterval::Never => None,
            SyncInterval::Seconds(seconds) => Some(seconds.get()),
        })
    }

    #[napi]
    pub fn has_origin(&self) -> bool { self.cabaret.has_origin() }

    // TODO-someday(joel): say what the sync left apart and found squashed, which the CLI prints.
    #[napi]
    pub async fn sync(&self) -> napi::Result<()> { self.blocking(|cabaret| cabaret.sync().map(drop)).await }

    #[napi]
    pub fn common_dir(&self) -> napi::Result<String> { path_string(self.cabaret.common_dir()).map_err(thrown) }
}
