# Bugs

Bugs agents have noticed but not fixed, recorded so they can be picked up later. Remove an entry once it is fixed.


## Importing a draft pull request endorses it

`PullRequest::events` in `crates/forge/src/github.rs` writes `Endorse` for the author in the opening event whether or not the pull request opened as a draft. A draft is not yet endorsed: the opening should endorse only when it opened ready, and `ReadyForReviewEvent` should carry the author's endorsement. Whether `ConvertToDraftEvent` withdraws it is undecided. Logs that already imported an opening keep the old event.
