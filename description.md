Turns on gix's object cache for each transaction, and opens the commit graph once per transaction
rather than for every merge base. On a debug build against this repository, home goes from about
650ms to 385ms, a change's page from 97 to 63 and its diff from 117 to 75.
