//! The web UI's files, as `pnpm --filter @cabaret/ui build` leaves them.

use std::{collections::BTreeMap, fs, path::Path};

use cabaret_lib::Result;

/// Under which each change has pages, home being at `/`.
const CHANGES: &str = "/changes/";

pub struct Ui {
    document: String,
    /// By the path each is served at, with its type.
    assets: BTreeMap<String, (&'static str, String)>,
}

impl Ui {
    /// Read from `dir`, once, so that every page served is of one build.
    pub fn read(dir: &Path) -> Result<Self> {
        let read = |path: &Path| fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()));
        let mut assets = BTreeMap::new();
        for (name, content_type) in [("ui.js", "text/javascript; charset=utf-8"), ("ui.css", "text/css; charset=utf-8")]
        {
            assets.insert(format!("/{name}"), (content_type, read(&dir.join(name))?));
        }
        Ok(Self { document: read(&dir.join("index.html"))?, assets })
    }

    /// The one document of every page, where `path` is one of them.
    pub fn page(&self, path: &str) -> Option<&str> {
        (path == "/" || path.starts_with(CHANGES)).then_some(&*self.document)
    }

    /// What is at `path`, with its type.
    pub fn asset(&self, path: &str) -> Option<(&'static str, &str)> {
        self.assets.get(path).map(|(content_type, body)| (*content_type, &**body))
    }
}
