One lock per change (`locks/change/<id>`) replaces the separate log and branch locks. Declaring a change's log, its branch, or both takes that lock; the `transact` API and the ref edits written are unchanged. Locks are taken workspaces first, then changes.

Actions that write only the log (mark, endorse, fixing parents, setting who reviews) read the branch too, and until now a commit or rebase could move it under them. They now wait for each other, up to the usual five seconds.

The two tests asserting that log and branch lock independently are replaced by ones asserting that a branch write waits for its change's lock and that another change's does not.

An old binary and a new one do not exclude each other, as the lock directory differs.
