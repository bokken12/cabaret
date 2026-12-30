use std::{net::SocketAddr, num::NonZeroU64, path::PathBuf, time::Duration};

use cabaret_forge::github::OAuthApp;
use clap::{Parser, ValueEnum};

use crate::auth::{Auth, Sessions};

/// What a deployment says of itself, by flag or environment, so that none of it lives here.
#[derive(Debug, Parser)]
#[command(name = "cabaret-server", version, about = "Keeps a clone synced with origin and serves Cabaret from it")]
pub struct Config {
    /// The clone to keep synced, which needs an origin. Forge import follows its
    /// `cabaret.forge.sync`, with `GITHUB_TOKEN` as its credential, or else git's own.
    #[arg(long, env = "CABARET_REPO")]
    pub repo: PathBuf,
    /// Seconds between syncs with origin.
    #[arg(long, env = "CABARET_SYNC_INTERVAL", default_value = "60")]
    sync_interval: NonZeroU64,
    /// Where to serve the web UI.
    #[arg(long, env = "CABARET_LISTEN", default_value = "127.0.0.1:8137")]
    pub listen: SocketAddr,
    /// The web UI as built, in `ui/dist` of where it was.
    #[arg(long, env = "CABARET_UI")]
    pub ui: PathBuf,
    /// How to tell who is asking. `local` does not: whoever reaches the server acts as the
    /// clone's git identity, as on your own device. `github` has them sign in with GitHub, to
    /// act as `github:<login>`.
    #[arg(long, env = "CABARET_AUTH")]
    auth: AuthKind,
    /// The client id of the GitHub OAuth app to sign in through, whose callback URL is this
    /// server's `/sign-in`.
    #[arg(long, env = "CABARET_GITHUB_CLIENT_ID", required_if_eq("auth", "github"))]
    github_client_id: Option<String>,
    /// That app's client secret; best given by the environment, where other users cannot read it.
    #[arg(long, env = "CABARET_GITHUB_CLIENT_SECRET", hide_env_values = true, required_if_eq("auth", "github"))]
    github_client_secret: Option<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AuthKind {
    Local,
    Github,
}

impl Config {
    pub fn sync_interval(&self) -> Duration { Duration::from_secs(self.sync_interval.get()) }

    pub fn auth(&self) -> Auth {
        match self.auth {
            AuthKind::Local => Auth::Local,
            AuthKind::Github => {
                let given = |value: &Option<String>| value.clone().expect("required when signing in with GitHub");
                let app = OAuthApp::new(given(&self.github_client_id), given(&self.github_client_secret));
                Auth::GitHub(Sessions::new(app))
            }
        }
    }
}
