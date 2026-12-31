//! The web UI's files, as its build leaves them.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
};

use cabaret_lib::Result;

/// Its files by path, built along with this.
#[cfg(embed_ui)]
static EMBEDDED: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/ui.rs"));

/// Under which each change has pages, home being at `/`.
const CHANGES: &str = "/changes/";

/// Under which are the scripts pages load once they need them, each named after what it holds.
pub const SPLIT_OFF: &str = "/assets/";

/// What of signing a visitor can do, which their page offers.
#[derive(Debug, Clone, Copy)]
pub enum Signing {
    In,
    Out,
}

/// What the UI is drawn in, which says which build it is and what of signing it offers.
const ROOT: &str = "<div id=\"root\"";

pub struct Ui {
    /// What tells this build from others, for a page to notice that it is of an earlier one.
    pub build: String,
    document: Cow<'static, str>,
    /// By the path each is served at, with its type.
    assets: BTreeMap<String, (&'static str, Cow<'static, str>)>,
}

impl Ui {
    /// The one built into this.
    #[cfg(embed_ui)]
    pub fn built() -> Result<Self> {
        Ok(Self::new(EMBEDDED.iter().map(|(path, text)| ((*path).to_owned(), Cow::Borrowed(*text)))))
    }

    /// The one last built where this was, read once, so that every page served is of one build.
    #[cfg(not(embed_ui))]
    pub fn built() -> Result<Self> {
        use std::{fs, path::Path};

        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/dist");
        let mut files = Vec::new();
        for dir in [dist.clone(), dist.join("assets")] {
            let entries = fs::read_dir(&dir)
                .map_err(|error| format!("{}: {error}; run `pnpm --filter @cabaret/ui build`", dir.display()))?;
            for entry in entries {
                let path = entry?.path();
                if path.is_file() {
                    let name = path.strip_prefix(&dist)?.to_str().expect("the build names files in ASCII").to_owned();
                    files.push((name, fs::read_to_string(&path)?.into()));
                }
            }
        }
        Ok(Self::new(files))
    }

    /// Of `files`, each by its path.
    pub fn new(files: impl IntoIterator<Item = (String, Cow<'static, str>)>) -> Self {
        let mut document = None;
        let mut assets = BTreeMap::new();
        for (path, text) in files {
            let content_type = match path.rsplit_once('.') {
                Some((_, "js")) => "text/javascript; charset=utf-8",
                Some((_, "css")) => "text/css; charset=utf-8",
                _ => {
                    assert_eq!(path, "index.html", "only scripts and styles go with the document");
                    document = Some(text);
                    continue;
                }
            };
            assets.insert(format!("/{path}"), (content_type, text));
        }
        let document = document.expect("the UI has a document");
        let mut hasher = DefaultHasher::new();
        (&document, &assets).hash(&mut hasher);
        let build = format!("{:016x}", hasher.finish());
        assert_eq!(document.matches(ROOT).count(), 1, "the UI is drawn in one place");
        Self { build, document, assets }
    }

    /// Whether the UI has a page at `path`.
    pub fn has_page(path: &str) -> bool { path == "/" || path.starts_with(CHANGES) }

    /// The one document of every page, for a visitor who can do `signing`.
    pub fn document(&self, signing: Option<Signing>) -> String {
        let signing = match signing {
            None => "",
            Some(Signing::In) => " data-signing=\"in\"",
            Some(Signing::Out) => " data-signing=\"out\"",
        };
        self.document.replacen(ROOT, &format!("{ROOT} data-build=\"{}\"{signing}", self.build), 1)
    }

    /// What is at `path`, with its type.
    pub fn asset(&self, path: &str) -> Option<(&'static str, &str)> {
        self.assets.get(path).map(|(content_type, body)| (*content_type, &**body))
    }
}
