//! Syncing on a schedule: every interval, and sooner when asked.

use std::{
    sync::{
        Mutex,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};

use cabaret_lib::{Cabaret, squashed_note};

/// How syncing stands.
#[derive(Debug, Clone, Default)]
pub struct Status {
    /// When a sync last went through.
    pub synced: Option<Instant>,
    /// Why the latest sync failed, if it did.
    pub failing: Option<String>,
}

/// The sync loop as the rest of the server reaches it.
pub struct Schedule {
    status: Mutex<Status>,
    wake: SyncSender<()>,
}

impl Schedule {
    /// A schedule, and the receiving end of it for [`run`].
    pub fn new() -> (Self, Receiver<()>) {
        // Room for one: asking again while a sync is already due adds nothing.
        let (wake, woken) = sync_channel(1);
        (Self { status: Mutex::default(), wake }, woken)
    }

    pub fn status(&self) -> Status { self.status.lock().expect("no holder panics").clone() }

    /// Sync soon rather than at the next interval, as after a write others are waiting to see.
    pub fn hasten(&self) {
        match self.wake.try_send(()) {
            Ok(()) | Err(TrySendError::Full(())) => {}
            Err(TrySendError::Disconnected(())) => panic!("the sync loop has stopped"),
        }
    }

    /// Sync once, recording how it went. A failure is logged and left for the next sync to retry.
    pub fn sync(&self, cabaret: &Cabaret) {
        let failing = match cabaret.sync() {
            Ok(synced) => {
                for (change, reason) in synced.apart {
                    eprintln!("sync kept {change}: {reason}");
                }
                for change in synced.squashed {
                    eprintln!("sync found {}", squashed_note(&change));
                }
                None
            }
            Err(error) => {
                eprintln!("sync failed: {error:?}");
                Some(format!("{error:?}"))
            }
        };
        let mut status = self.status.lock().expect("no holder panics");
        if failing.is_none() {
            status.synced = Some(Instant::now());
        }
        status.failing = failing;
    }
}

/// Sync `cabaret` now, then every `interval` and whenever `woken`, forever.
pub fn run(cabaret: &Cabaret, schedule: &Schedule, woken: &Receiver<()>, interval: Duration) -> ! {
    loop {
        schedule.sync(cabaret);
        match woken.recv_timeout(interval) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => unreachable!("the schedule holds the sending end"),
        }
    }
}
