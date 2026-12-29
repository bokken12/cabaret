use std::path::PathBuf;

use cabaret_lib::{Actor, Cabaret, Identity, Result};
use clap::{Parser, Subcommand, ValueHint};

pub mod args;
pub mod change;
pub mod config;
pub mod diff;
pub mod workspace;

use crate::{change::ChangeCommand, config::ConfigCommand, workspace::WorkspaceCommand};

#[derive(Subcommand)]
enum Command {
    Change {
        #[command(subcommand)]
        command: ChangeCommand,
    },
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Exchange change logs and branches with origin: merge its logs and branches into yours,
    /// then push yours back. A branch whose workspace has uncommitted changes is left as it is.
    /// Only origin's default branch and those of open changes with logs are exchanged; the rest
    /// are fetched as refs/remotes/origin/*. A branch origin has all of is then deleted here, unless
    /// a workspace holds it.
    Sync {
        /// Only list what syncing would write to the forge, a line each: the pull requests it would
        /// open, and the fields of others it would edit. This goes by what the last sync brought,
        /// takes forge-sync to be import-export whatever it is, and leaves out what would be pushed.
        #[arg(long)]
        dry_run: bool,
        /// Identity to list that for; defaults to git's user.email.
        #[arg(long = "as", requires = "dry_run")]
        syncer: Option<Identity>,
    },
    /// Show your open changes as a stack graph.
    Home {
        /// Identity to view as; defaults to git's user.email.
        #[arg(long = "as")]
        viewer: Option<Identity>,
    },
    /// Make a new repository. An empty directory gets one laid out with a workspace per change
    /// beside it; a directory with contents becomes the main workspace, as git init does.
    Init {
        /// Directory to initialize in
        #[arg(value_hint = ValueHint::DirPath)]
        dir: Option<PathBuf>,
        /// Clone this repository instead of starting empty.
        #[arg(long)]
        from: Option<String>,
    },
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommand,
    },
}

#[derive(Parser)]
#[command(name = "cab", version, about = "Cabaret Code Review")]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

pub fn run() -> Result<()> {
    let cli = Cli::parse();
    let cabaret = || Cabaret::open(std::env::current_dir()?);

    match cli.command {
        Command::Change { command } => command.run(&cabaret()?)?,
        Command::Config { command } => command.run(cabaret()?)?,
        Command::Sync { dry_run: true, syncer } => {
            let mut cabaret = cabaret()?;
            if let Some(syncer) = syncer {
                cabaret = cabaret.acting_as(Actor::Viewer(syncer));
            }
            for export in cabaret.forge_exports()? {
                println!("{export}");
            }
        }
        Command::Sync { dry_run: false, .. } => {
            let cabaret = cabaret()?;
            let synced = ignoring_sigpipe(|| cabaret.sync())?;
            for (change, reason) in synced.apart {
                println!("kept {change}: {reason}");
            }
            for change in synced.squashed {
                println!(
                    "squashed {change}: the forge landed it without its history, so whatever was built on it meets its work again when rebasing"
                );
            }
        }
        Command::Home { viewer } => {
            let cabaret = cabaret()?;
            let viewer = match viewer {
                Some(viewer) => viewer,
                None => cabaret.identity()?,
            };
            print!("{}", cabaret.home_text(&viewer)?);
        }
        Command::Init { dir, from } => {
            let dir = match dir {
                Some(dir) => dir,
                None => std::env::current_dir()?,
            };
            ignoring_sigpipe(|| Cabaret::init(&dir, from.as_deref()))?;
        }
        Command::Workspace { command } => command.run(&cabaret()?)?,
    }

    Ok(())
}

/// Run `f` with SIGPIPE ignored rather than fatal, as `main` leaves it. gix talks to origin
/// through a child process (`ssh`, `git-upload-pack`) and may write to it after it has closed its
/// end, which is an error for gix to handle, not a reason to die mid-sync.
fn ignoring_sigpipe<T>(f: impl FnOnce() -> T) -> T {
    // SAFETY: only the disposition of a signal nothing here handles is changed.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let out = f();
    // SAFETY: as above.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    out
}
