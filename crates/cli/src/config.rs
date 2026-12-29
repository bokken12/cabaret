use cabaret_lib::{
    Cabaret, ForgeCheck, ForgeExportLimit, ForgeExporting, ForgeSyncing, Hints, Identity, PageFormat, Prefix, Result,
    Scope, Setting, SyncInterval,
};
use clap::Subcommand;

#[derive(Subcommand)]
pub enum ConfigCommand {
    /// Who you act as: git's user.email.
    Identity {
        #[command(subcommand)]
        command: SettingCommand<Identity>,
    },
    /// Put before the generated id of each change you create, like joel/ to have your name on its
    /// branch; strftime escapes like %Y%m%d expand to the date it is created. Unset, there is none.
    Prefix {
        #[command(subcommand)]
        command: SettingCommand<Prefix>,
    },
    /// Whether editors show keybinding hints, such as on a change's tabs; true unless set false.
    Hints {
        #[command(subcommand)]
        command: SettingCommand<Hints>,
    },
    /// How VS Code shows pages: html, laid out as on the web; or text, in a buffer the editor's own
    /// keys work in. Html unless set; windows already open take it up once reloaded.
    Pages {
        #[command(subcommand)]
        command: SettingCommand<PageFormat>,
    },
    /// What syncing exchanges with origin's forge: off; import, reading its pull requests into
    /// changes' logs; or import-export, also opening and editing pull requests to match your
    /// changes. Off unless set: one device can import for everyone, through the logs.
    ForgeSync {
        #[command(subcommand)]
        command: SettingCommand<ForgeSyncing>,
    },
    /// Whose changes syncing exports, where forge-sync is import-export: yours, or all, for one
    /// device exporting for everyone. Yours unless set.
    ForgeExport {
        #[command(subcommand)]
        command: SettingCommand<ForgeExporting>,
    },
    /// The most pull requests one sync may open or edit; one that would do more does none. 10
    /// unless set.
    ForgeExportLimit {
        #[command(subcommand)]
        command: SettingCommand<ForgeExportLimit>,
    },
    /// Whether syncing posts the review check on each of origin's pull requests: whether its
    /// review lets its change land. False unless set: one device posts for everyone.
    ForgeCheck {
        #[command(subcommand)]
        command: SettingCommand<ForgeCheck>,
    },
    /// Seconds between editors' background syncs with origin, 0 for never; 60 unless set.
    SyncInterval {
        #[command(subcommand)]
        command: SettingCommand<SyncInterval>,
    },
}

#[derive(Subcommand)]
pub enum SettingCommand<S: Setting + Clone + Send + Sync + 'static> {
    Show,
    Set {
        #[arg(value_parser = parse::<S>)]
        value: S,
        /// Set it for every repository, not just this one.
        #[arg(long)]
        global: bool,
    },
    Unset {
        /// Unset it for every repository, not just this one.
        #[arg(long)]
        global: bool,
    },
}

fn parse<S: Setting>(value: &str) -> std::result::Result<S, String> {
    value.parse().map_err(|error| format!("{error:?}"))
}

fn scope(global: bool) -> Scope {
    match global {
        false => Scope::Local,
        true => Scope::Global,
    }
}

impl ConfigCommand {
    pub fn run(self, cabaret: Cabaret) -> Result<()> {
        match self {
            ConfigCommand::Identity { command } => command.run(cabaret),
            ConfigCommand::Prefix { command } => command.run(cabaret),
            ConfigCommand::ForgeSync { command } => command.run(cabaret),
            ConfigCommand::ForgeExport { command } => command.run(cabaret),
            ConfigCommand::ForgeExportLimit { command } => command.run(cabaret),
            ConfigCommand::ForgeCheck { command } => command.run(cabaret),
            ConfigCommand::Hints { command } => command.run(cabaret),
            ConfigCommand::Pages { command } => command.run(cabaret),
            ConfigCommand::SyncInterval { command } => command.run(cabaret),
        }
    }
}

impl<S: Setting + Clone + Send + Sync + 'static> SettingCommand<S> {
    fn run(self, mut cabaret: Cabaret) -> Result<()> {
        match self {
            SettingCommand::Show => match cabaret.config::<S>()? {
                Some(value) => println!("{value}"),
                None => Err(format!("{} is not set", S::KEY))?,
            },
            SettingCommand::Set { value, global } => cabaret.set_config(scope(global), &value)?,
            SettingCommand::Unset { global } => cabaret.unset_config::<S>(scope(global))?,
        }
        Ok(())
    }
}
