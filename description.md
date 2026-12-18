Joining origin's log and importing forge events work on a log, not on what it folds to. They move from `Change` to a small `Log` handle (name and head commit) that `Store::edit_log` loads instead of a `Change`.

No behaviour change and no test changes. `import` reads the current description from the head commit's file, which is the value `Change.description` held.

It is here so that, up the stack, these can run for a name that is not yet a change.