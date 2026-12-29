The server runs unattended, so its log is read long after the fact, and a line such as "sync failed" with no time can't be matched to a network outage or to the host having been asleep. Each line now starts with the local time and its UTC offset:

    2026-12-28 19:58:49 -08:00 sync failed: …

A message of several lines, such as a failed push's, is dated on its first. Panics are still printed by Rust's own hook, without a time. `cab`'s output is unchanged.