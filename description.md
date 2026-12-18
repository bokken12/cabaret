`Metadata` (a change's log state) and `Branch` (its tip) become one `Change`. Meant as a respelling: no test expectation changes.

- `txn.change(id)` replaces `txn.metadata(id)` and `txn.branch(id)`.
- `Store::transact` declares changes and workspaces; `update_metadata` is `update_change`; `BranchOp` is gone, an insert being a declared change with no branch on which the closure calls `create(tip)`.
- Questions that took both halves (`branch.x(metadata)`) are methods with no extra argument.
- `metadata.rs` is renamed `change.rs`; `branch.rs` and `review.rs` stay as `impl Change` blocks. The old `Branch` survives as a private `Side`, for merge sides that are no change.
- `Branch::reviewing` and `Branch::landed` are renamed `up_for_review_by` and `lands`, as each would collide with a field.

The tip is optional for now: a change can have a log and no branch here. `tip()` fails where `txn.branch(id)?` did, with the same error, and a bare `change.tip()?;` stands wherever an action declared a branch it asked nothing of. Later changes in the stack make the tip definite.

Not identical, all in a repository already broken:
- A change is read whole, so a branch that points at no commit now fails reads that wanted only its log: joining origin's logs at the start of a sync, titles, open children, ancestors.
- When a missing branch coincides with an unreadable log or workspace, the other error may be reported first.
- Declaring one change twice in a transaction says "change" where it said "metadata" or "branch".
