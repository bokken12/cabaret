Creating a change gets its own entry, `Store::create(allow, id, others, f)`: `f` returns the new change, built with `Change::create(txn, id, tip)`, and the store writes it against nothing logged and no branch. The old way declared the name like any other change and called `create(tip)` on what was loaded.

`forge()` returns a `ForgeChange` of title, parents and description, the only fields its callers read, rather than a whole `Change` whose other fields were not the forge's.

One behaviour change: creating under a name that has only a log (branch gone here and on origin, no archive tip) is refused as already existing. Before, the new branch took the old log's review. Covered by `creating_over_a_log_whose_branch_is_gone_is_refused`. Names with a branch, here or on origin, were refused already; the check now runs before the closure.

`transact_` becomes private.