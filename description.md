Archived changes no longer cost origin a log ref and a branch each for ever. At the end of a sync, the log of every quiet archived change moves into `refs/cabaret/archive`, and its branch is deleted.

A change is quiet when nothing has been written to its log for `quiet-days` (30 unless set), no open change is on it, and its branch has no commits that archiving did not know of.

- **Any device does the move.** One atomic push updates the archive and deletes the refs, each only if origin still has it as last seen. A device that loses a race changes nothing.
- **Stale devices do not undo it.** Before pushing, sync drops a local log that the archive holds all of.
- **Late writes are kept.** A log with writes the archive lacks is merged with the archived one and pushed, so it has its own ref again until it is quiet.
- **Local branches go too**, unless a workspace holds them or they have commits the archive does not keep.
- **Protected branches stay.** If origin refuses to delete a branch, the logs still move.

Archives that never recorded a tip get one as they move, so the work they left stays reachable. One sync moves at most 100 logs.

If an archived change still has an open pull request on the forge, deleting its branch closes that pull request.

This settles question 18 of `docs/agent/open-questions.md`, except for how to purge a secret from a log, which stays open.
