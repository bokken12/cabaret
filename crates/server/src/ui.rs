//! The web UI's files, as `pnpm --filter @cabaret/ui build` leaves them.

use std::{collections::BTreeMap, fs, path::Path};

use cabaret_lib::Result;

/// Under which each change has pages, home being at `/`.
const CHANGES: &str = "/changes/";

/// Under which are the scripts pages load once they need them, each named after what it holds.
pub const SPLIT_OFF: &str = "/assets/";

const SCRIPT: &str = "text/javascript; charset=utf-8";

/// What of signing a visitor can do, which their page offers.
#[derive(Debug, Clone, Copy)]
pub enum Signing {
    In,
    Out,
}

/// What the UI is drawn in, which says what of signing it offers.
const ROOT: &str = "<div id=\"root\"";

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
        let document = read(&dir.join("index.html"))?;
        assert_eq!(document.matches(ROOT).count(), 1, "the UI is drawn in one place");
        Ok(Self { document, assets })
    }

    /// Whether the UI has a page at `path`.
    pub fn has_page(path: &str) -> bool { path == "/" || path.starts_with(CHANGES) }

    /// The one document of every page, for a visitor who can do `signing`.
    pub fn document(&self, signing: Option<Signing>) -> String {
        let signing = match signing {
            None => return self.document.clone(),
            Some(Signing::In) => "in",
            Some(Signing::Out) => "out",
        };
        self.document.replacen(ROOT, &format!("{ROOT} data-signing=\"{signing}\""), 1)
    }

    /// What is at `path`, with its type.
    pub fn asset(&self, path: &str) -> Option<(&'static str, &str)> {
        self.assets.get(path).map(|(content_type, body)| (*content_type, &**body))
    }
}
