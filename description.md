An archived change whose branch gained commits read as open, whatever its log said. That left it open with its pull request closed, and unarchiving it, which would reopen the pull request, did nothing.

A change is now archived or not by its log alone. One whose branch holds commits that neither what was archived nor its parents have asks its owners to unarchive it, on its page and in their inbox. Unarchiving takes those commits up, for review and landing of them alone. They are synced like any others, and keep the change's log and branch from being cleared away.

This goes back on an earlier decision, that such a change reopen by itself so that its reviewers see the work at once. Now only its owners do, until one of them unarchives it.
