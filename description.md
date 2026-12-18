A change is what has a tip: what its archive recorded, else its local branch, else origin's as last fetched. A log left with none of these is no change, though it is kept, and is the change it was once its branch is back. So `Change.tip` is a plain `RevisionId`, `tip()` cannot fail, and `Change::load` returns an `Option`.

- `txn.find(id)` is the `Option`; `txn.change(id)` fails with `no change is named <id>`, for such a log as for a name never used. Writes to one fail the same way, so it cannot be archived, marked or titled.
- A parent that is no change is walked through to what its log lands into, as an archived parent is (`txn.existing`, `fixed_parents`, `ancestors`); the child's bases, conflicts and next step (fix parents) follow. Landing into one, or rebasing onto one by name, is an error.
- `Cabaret::orphans()` lists the logs that are no change, folding them only when asked.
- `set` folds into `move_to`; `keep_local` and `archive` no longer fail.

Tests: `existence.rs`. Two expectations elsewhere change to the new message.

Worth knowing:
- A landed change that is no longer one (first-format archive, or permanent, with its branch deleted) drops out of its parent's list of lands.
- A forge merge whose base is no change here fails that sync and the parent is never told. Unreachable while stale origin refs keep bases alive; reachable once sync prunes.
- A branch made with git under such a log's name still takes the log's review (TODO on `load`).
- A change whose only parents are no change and have no parents reads as its own base until fixed.
- `at_land` finds its land's revision before folding, so walks the log twice.