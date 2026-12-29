use std::{collections::BTreeSet, path::PathBuf};

use cabaret_lib::{Cabaret, ChangeId, Result, WorkspaceId, safeguard::SafeguardKind};
use clap::{Subcommand, ValueHint};

use crate::args::{change_completer, safeguard_kind};

#[derive(Subcommand)]
pub enum WorkspaceCommand {
    /// Create a workspace with a change checked out, beside the main one unless told where.
    Add {
        #[arg(add = change_completer())]
        change: ChangeId,
        #[arg(long, value_hint = ValueHint::DirPath)]
        path: Option<PathBuf>,
    },
    /// Swap the change held in this workspace.
    Switch {
        #[arg(add = change_completer())]
        switch_to: ChangeId,
        #[arg(long, add = change_completer())]
        change: Option<ChangeId>,
        #[arg(long, value_hint = ValueHint::DirPath, conflicts_with = "change")]
        path: Option<PathBuf>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
    List,
    /// Find the path of the workspace holding a change.
    Path {
        #[arg(add = change_completer())]
        change: ChangeId,
    },
    /// Remove every workspace whose change is archived.
    Prune,
    /// Remove the workspace holding a change, or the one at a path.
    Remove {
        #[arg(add = change_completer(), required_unless_present = "path")]
        change: Option<ChangeId>,
        #[arg(long, value_hint = ValueHint::DirPath, conflicts_with = "change")]
        path: Option<PathBuf>,
        #[arg(long, hide = true, value_parser = safeguard_kind())]
        allow: Vec<SafeguardKind>,
    },
}

impl WorkspaceCommand {
    pub fn run(self, cabaret: &Cabaret) -> Result<()> {
        match self {
            WorkspaceCommand::Add { change, path } => {
                let path = cabaret.workspace_add(&change, path)?;
                println!("{}", path.display());
                let uncloned = cabaret.uncloned_submodules(cabaret.workspace_at(&path)?.to_ref())?.len();
                if uncloned > 0 {
                    eprintln!("submodules not cloned: {uncloned}; get one with `git submodule update --init <path>`");
                }
            }
            WorkspaceCommand::Switch { switch_to, change, path, allow } => {
                let workspace = match named(cabaret, change, path)? {
                    Some(workspace) => workspace,
                    None => cabaret.workspace_current()?.ok_or("not in a workspace; pass --change or --path")?,
                };
                cabaret.workspace_switch(workspace.to_ref(), &switch_to, &BTreeSet::from_iter(allow))?;
            }
            WorkspaceCommand::List => {
                let titles = cabaret.titles()?;
                for (workspace, change) in cabaret.workspaces()? {
                    match change {
                        Some(change) => match titles.get(&change) {
                            Some(title) => println!("{workspace}\t{change}\t{title}"),
                            None => println!("{workspace}\t{change}"),
                        },
                        None => println!("{workspace}\t(detached)"),
                    }
                }
            }
            WorkspaceCommand::Path { change } => {
                let workspace = cabaret.workspace_of(&change)?;
                println!("{}", cabaret.workspace_path(workspace.to_ref())?.display());
            }
            WorkspaceCommand::Prune => {
                let prune = cabaret.workspace_prune()?;
                for workspace in &prune.removed {
                    println!("removed {workspace}");
                }
                for (workspace, reason) in &prune.kept {
                    println!("kept {workspace}: {reason}");
                }
            }
            WorkspaceCommand::Remove { change, path, allow } => {
                let workspace = named(cabaret, change, path)?.expect("clap requires one of change or path");
                cabaret.workspace_remove(workspace.to_ref(), &BTreeSet::from_iter(allow))?;
            }
        }

        Ok(())
    }
}

/// The workspace a command names by change or by path; clap keeps the two exclusive.
fn named(cabaret: &Cabaret, change: Option<ChangeId>, path: Option<PathBuf>) -> Result<Option<WorkspaceId>> {
    Ok(match (change, path) {
        (Some(change), _) => Some(cabaret.workspace_of(&change)?),
        (None, Some(path)) => Some(cabaret.workspace_at(&path)?),
        (None, None) => None,
    })
}
