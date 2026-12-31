use std::{net::TcpListener, sync::Arc, thread};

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

/// Ends the process if the thread holding it unwinds, rather than leave the rest running without it.
struct AbortOnUnwind;

impl Drop for AbortOnUnwind {
    fn drop(&mut self) { std::process::abort() }
}

fn main() -> Result<()> {
    let config = Config::parse();
    let ui = Ui::built()?;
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
    let listener = TcpListener::bind(config.listen)?;
    log(format_args!("serving {} on http://{}", config.repo.display(), config.listen));
    // Whoever a server answers is not at its device, whatever they act as.
    let app = App {
        cabaret: cabaret.rendering_for(Audience::Elsewhere),
        schedule: Arc::clone(&schedule),
        exports,
        auth: config.auth(),
        ui,
    };
    thread::scope(|scope| {
        let (cabaret, schedule, interval) = (&cabaret, &*schedule, config.sync_interval());
        scope.spawn(move || {
            let _syncing = AbortOnUnwind;
            sync::run(cabaret, schedule, &woken, interval)
        });
        // Returning would wait for the sync loop, which never ends.
        let _serving = AbortOnUnwind;
        http::serve(listener, http::router(app)).expect("the server can serve");
    });
    Ok(())
}
