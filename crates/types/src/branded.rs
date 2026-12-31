//! How the value types are written in TypeScript: as strings, each told apart from the others.

use ts_rs::{Config, TS};

use crate::{change_id::ChangeId, identity::Identity, repo_path::RepoPath, revision::RevisionId};

macro_rules! branded {
    ($($t:ident),*) => {$(
        impl TS for $t {
            type WithoutGenerics = Self;
            type OptionInnerType = Self;

            fn name(_: &Config) -> String { stringify!($t).to_owned() }

            fn inline(config: &Config) -> String { Self::name(config) }

            fn decl(config: &Config) -> String {
                let name = Self::name(config);
                format!("type {name} = string & {{ readonly is: \"{name}\" }};")
            }

            fn decl_concrete(config: &Config) -> String { Self::decl(config) }

            fn output_path() -> Option<std::path::PathBuf> { Some(concat!(stringify!($t), ".ts").into()) }
        }
    )*};
}

branded!(ChangeId, Identity, RepoPath, RevisionId);
