`Metadata` (what a change's log says) and `Branch` (its tip) become one flat `Change`: `change.title`, `change.tip`. Questions that took both, `branch.x(metadata)`, are methods with no extra argument, and the assertion that the two were of one change is gone.

- `transact` takes one list of `ChangeOp`s and hands out one array of changes. `update_metadata` is `update`.
- `txn.change(id)` replaces `txn.metadata(id)` and `txn.branch(id)`. `txn.tip(id)` reads a tip without folding the log.
- A merge takes `LabeledRevision`s, where it took `Branch`es made up for the purpose.
- `carry_review` takes the child, the parent and the parent's tip before the land.

A change is what has a branch, so `tip` is always there and writing to a change without one fails. Two things still read a log that has none:

- `txn.standing(id)` gives a change's parents, latest land, and whether it is archived or permanent, for changes that depend on one whose branch is gone. It repeats five arms of the fold; `standing_is_the_same_without_the_branch` holds the two together.
- `ChangeOp::Log` writes a log alone, reading the change at a given tip. A forge's merge can be imported before either branch is here, and failing there would leave the parent never told of the land, since the next sync finds it already recorded. Moving the tip of one so declared panics.

Behavior changes:
- Writing to a change whose branch is gone fails, a title for instance. Joining origin's log and importing from a forge still work.
- Transactions that only move or lock a branch (discard, workspace add, switch and remove, syncing a branch) now fold the log too, so one written in a format this Cabaret cannot read stops them.
- Forge exports skip changes with no local branch.

`missing_branch.rs` covers what works without a branch and what does not.