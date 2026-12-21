A transaction used to hand operations a mutable `Metadata`, then solve for the actions taking the committed state to the mutated one (`actions_since`). Operations now say what they do: `metadata.record(action)` applies the action to the in-flight state and queues it for the log, and the transaction writes what was recorded.

- The folded state moves to `Logged`, which `Metadata` derefs to read-only, so nothing can change it except through an action. The asserts in `actions_since` for changes no action expresses go with it.
- `set_owners` and `set_parents` record the removes and adds that reach a given set; `describe` sets the description, which stays a file.
- `land` records the land before carrying review: `at_land` reads the change as the land left it, which the diff's fixed order used to arrange.

Behaviour change: an action already in effect is written rather than dropped, where the operation does not return early itself (retitling to the same title, re-marking a file, adding an owner twice, unendorsing twice, saving an unchanged description). Three tests that pinned the log head across such writes now check the state instead.

No change to the log format.