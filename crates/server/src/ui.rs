//! The web UI's files, as `pnpm --filter @cabaret/ui build` leaves them.

use std::{collections::BTreeMap, fs, path::Path};

use cabaret_lib::Result;

/// Under which each change has pages, home being at `/`.
const CHANGES: &str = "/changes/";

/// Under which are the scripts pages load once they need them, each named after what it holds.
pub const SPLIT_OFF: &str = "/assets/";

const SCRIPT: &str = "text/javascript; charset=utf-8";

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
        assets.insert("/ui.js".to_owned(), (SCRIPT, read(&dir.join("ui.js"))?));
        assets.insert("/ui.css".to_owned(), ("text/css; charset=utf-8", read(&dir.join("ui.css"))?));
        for entry in fs::read_dir(dir.join("assets"))? {
            let path = entry?.path();
            let name = path.file_name().and_then(|name| name.to_str()).expect("the build names files in ASCII");
            assert!(
                path.extension().is_some_and(|extension| extension == "js"),
                "only scripts are split off, not {name}"
            );
            assets.insert(format!("{SPLIT_OFF}{name}"), (SCRIPT, read(&path)?));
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
