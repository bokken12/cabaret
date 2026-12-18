After its fetch, `sync` deletes each `refs/remotes/origin/<branch>` it had before that the fetch no longer maps, so a change read at origin's branch is none once origin deletes it, and is back when the branch is. Origin's log refs are not pruned.

Forge imports become two passes (`import_pull_requests`): every history is recorded before any parent is told of a merge. A parent merged in turn with its head deleted is a change only by the archive its own history records, so a stack merged on the forge no longer depends on import order. `import_pull_request` is the one-element case.

Behaviour to check:
- A merge whose base is still no change after all histories are recorded tells no parent, where it would now fail the sync. The parent lacks the land and the carried review if its branch returns (TODO).
- Review is not carried into an archived parent on a forge merge: measured as its own land left it, carrying credited reviewers of the child with the parent's files. Its reviewers read the child's work again (TODO).
- A branch origin deleted under an open change that has a local branch here is pushed back on the next sync, as before; an archived one stays deleted. Both pinned; TODO in `sync_branch`.

Not addressed: a workspace whose head names a pruned orphan cannot switch away.