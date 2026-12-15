# Bugs

Bugs agents have noticed but not fixed, recorded so they can be picked up later. Remove an entry once it is fixed.

## Landing leaves parent-only reviewers the child's work

`review.md` says that on a land, someone who had finished reviewing the parent and has nothing to review in the child is fast-forwarded in the parent. `carry_review` (`crates/lib/src/cabaret.rs`) visits only the child's reviewers, so an owner of the parent alone is never fast-forwarded, and is left every file the child brought in to review. An owner of a long-lived branch others land into, such as a team's integration branch, would owe review of everything landed in it. `docs/agent/monorepo-deployment.md` plans to replace these writes with the landing rules computed when reading.

## Importing a merge archives permanent changes

A forge `MergedEvent` imports as the land and an unconditional `SetArchived { archived: true }` (`crates/forge/src/github.rs`). Landing through `cab` leaves a permanent change open, so the two disagree: a permanent change merged on GitHub is archived.
