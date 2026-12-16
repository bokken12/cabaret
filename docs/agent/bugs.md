# Bugs

Bugs agents have noticed but not fixed, recorded so they can be picked up later. Remove an entry once it is fixed.

## Importing a merge archives permanent changes

A forge `MergedEvent` imports as the land and an unconditional `SetArchived { archived: true }` (`crates/forge/src/github.rs`). Landing through `cab` leaves a permanent change open, so the two disagree: a permanent change merged on GitHub is archived.
