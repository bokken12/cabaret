A change with no local branch is read at `refs/remotes/origin/<id>` as last fetched. A local branch exists only for a change written to or checked out here: the first move of its tip, or a workspace taking it, creates the branch. Marking, endorsing and other log-only writes create none.

- `sync` brings level only the default branch and the local branches of unarchived logged changes, so its work follows what you work on. It no longer makes a local branch for every open change.
- `changes()` lists local branches and origin's branches that have a log, as a set.
- `Change` records whether a local branch holds its tip; the store decides ref edits by the local tip, and pushes use it alone.
- A dry-run land restores the parent as it was read rather than moving its tip back, which would have made a local branch for a parent read at origin.

Worth knowing:
- Others' changes are as fresh as the last fetch, and stay readable after origin deletes the branch, since nothing prunes yet.
- Creating a change named as a branch that exists only on origin is now refused as already existing.
- Archived changes whose branch is still on origin are now listed on every clone.
- A local branch, once made, is kept and synced; clones keep the ones they have.

The tip stays optional here: a change with a log and no branch at either place still fails as before.
