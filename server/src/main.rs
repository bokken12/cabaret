use cabaret_lib::{Cabaret, Result};
use cabaret_server::{
    config::Config,
    sync::{self, Schedule},
};
use clap::Parser;

fn main() -> Result<()> {
    let config = Config::parse();
    let cabaret = Cabaret::open(&config.repo)?;
    if !cabaret.has_origin() {
        Err(format!("{} has no origin to sync with", config.repo.display()))?;
    }
    let (schedule, woken) = Schedule::new();
    sync::run(&cabaret, &schedule, &woken, config.sync_interval())
}
