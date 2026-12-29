A mistake in the logs, or in Cabaret, could have a sync edit a great many pull requests at once. A sync with more than 10 to open or edit now does none of them, and `cab config forge-export-limit set` sets how many.

Holding them back does not fail the sync, as that would keep changes from landing. The server logs it, and `/exports` and `cab sync --dry-run` say so beside what is pending.

CR(joel for claude): this seems bad/unnecesary