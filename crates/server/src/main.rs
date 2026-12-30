use std::{sync::Arc, thread};

use cabaret_lib::{Audience, Cabaret, Result};
use cabaret_server::{
    app::App,
    config::Config,
    exports::Exports,
    http,
    log::log,
    sync::{self, Schedule},
    ui::Ui,
};
use clap::Parser;

/// Requests answered at once; each waits mostly on the disk.
const WORKERS: usize = 8;

/// Ends the process if the thread holding it unwinds, rather than leave the rest running without it.
struct AbortOnUnwind;

impl Drop for AbortOnUnwind {
    fn drop(&mut self) { std::process::abort() }
}

fn main() -> Result<()> {
    let config = Config::parse();
    let exports = Arc::new(Exports::default());
    let cabaret = Cabaret::open(&config.repo)?.telling_exports({
        let exports = Arc::clone(&exports);
        move |exported| exports.record(exported)
    });
    if !cabaret.has_origin() {
        Err(format!("{} has no origin to sync with", config.repo.display()))?;
    }
    let (schedule, woken) = Schedule::new();
    let schedule = Arc::new(schedule);
    let server = tiny_http::Server::http(config.listen)?;
    log(format_args!("serving {} on http://{}", config.repo.display(), config.listen));
    // Whoever a server answers is not at its device, whatever they act as.
    let app = App {
        cabaret: cabaret.rendering_for(Audience::Elsewhere),
        schedule: Arc::clone(&schedule),
        exports,
        auth: config.auth(),
        ui: Some(Ui::read(&config.ui)?),
    };
    thread::scope(|scope| {
        let (cabaret, schedule, interval) = (&cabaret, &*schedule, config.sync_interval());
        scope.spawn(move || {
            let _syncing = AbortOnUnwind;
            sync::run(cabaret, schedule, &woken, interval)
        });
        for _ in 0..WORKERS {
            scope.spawn(|| http::serve(&server, &app));
        }
    });
    Ok(())
}
