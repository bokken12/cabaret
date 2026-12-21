Operations used to mutate a `Change`'s fields, and its transaction then solved for the actions taking the committed state to the mutated one (`actions_since`), a hand-kept inverse of `apply`. Operations now say what they do: `change.record(action)` applies the action and queues it for the log, and the transaction writes what was recorded.

- What the log says moves to `Logged`, which `Change` derefs to read-only, so nothing changes it but an action. The asserts for changes no action expresses go, as does the chance of a field `actions_since` forgot (`queue`) being dropped silently.
- `Standing` goes: `Logged` needs no branch, so `txn.logged` returns that whether or not there is one. The test that the two folds agreed goes with it.
- `set_owners` and `set_parents` record the adds and removes reaching a given set. A `set` action would be less code but merge worse: fixing parents, which happens unasked after a land, would drop a parent added meanwhile on another device.
- `land` records the land before carrying review, since `at_land` reads the log up to the land; `actions_since` had ordered them so.

Behaviour change: an action already in effect is written unless its operation returns early (same title or description, re-marking a file, re-adding an owner, unendorsing twice). Where devices disagree, such a write now counts as the later one. Three tests that pinned the log head across these now check the state or leave them out.

The log format is unchanged.