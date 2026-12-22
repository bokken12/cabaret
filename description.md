`cab config sync-interval set 0` is what to run before rewriting history, but VS Code windows already open kept syncing: each read git config as it was when the window opened. A window opened with syncing off also never started once it was turned on.

`Cabaret::config` now reads config from disk each time. A window that is not to sync looks again every 60 seconds, so turning syncing off takes effect before the next sync, and turning it on within a minute. The page format is read the same way, so it no longer waits for a window to reload.

A read took about 2 ms (7 to 11 ms at the 95th percentile) with a debug build on a heavily loaded machine, against 0.01 ms before. It runs on the extension host's thread once per page opened and once per sync, so it is left synchronous.

Not changed: whether the repository has an origin, and git's user.email, are still read as of opening. The timer in the extension has no test; the config read does.