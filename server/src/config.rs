use std::{net::SocketAddr, num::NonZeroU64, path::PathBuf, time::Duration};

use clap::Parser;

/// What a deployment says of itself, by flag or environment, so that none of it lives here.
#[derive(Debug, Parser)]
#[command(name = "cabaret-server", version, about = "Keeps a clone synced with origin and serves Cabaret from it")]
pub struct Config {
    /// The clone to keep synced, which needs an origin. Forge import follows its
    /// `cabaret.forge.sync`, with `GITHUB_TOKEN` as its credential.
    #[arg(long, env = "CABARET_REPO")]
    pub repo: PathBuf,
    /// Seconds between syncs with origin.
    #[arg(long, env = "CABARET_SYNC_INTERVAL", default_value = "60")]
    sync_interval: NonZeroU64,
    /// Where to serve the web UI. Whoever reaches it acts as the clone's git identity, so it is
    /// for a network that is trusted.
    #[arg(long, env = "CABARET_LISTEN", default_value = "127.0.0.1:8137")]
    pub listen: SocketAddr,
}

impl Config {
    pub fn sync_interval(&self) -> Duration { Duration::from_secs(self.sync_interval.get()) }
}
