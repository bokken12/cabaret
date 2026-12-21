One lock per change (`locks/change/<id>`) replaces the separate metadata and branch locks. What transactions declare and write is unchanged.

Actions that write only the log or only the branch often read the other: a commit checks that the change is not archived, a rebase reads its parents, marking reads the tip. Until now these could move meanwhile. They now wait for each other, up to the usual five seconds, so marking or endorsing a change fails if a rebase of it takes longer.

The two tests asserting that metadata and branch lock independently are replaced by one asserting that a rebase waits for its change's lock.

An older Cabaret and this one do not exclude each other while both run, as the lock directory differs; git's own check of each ref's expected value still stops one from overwriting the other's.