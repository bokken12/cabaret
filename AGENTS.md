# Cabaret

In the Cabaret repository, please follow Cabaret conventions. Notably:

- Write your features as cabaret changes.
- Commit eagerly to share your work, but don't land yourself without review.
- Prefer dogfooding `cab` CLI to plain `git`. You can run your local CLI with `pnpm cab`.
- If you notice something that could be improved about Cabaret, consider adding it as a separate change for review.
- Slice diffs thinly. If you're working on a bigger project consider whether you can split it into a stack of smaller pieces.

`docs/` describes the main architectural decisions. Within it, agents are restricted to the `agent` subfolder so that the top level is preserved for more concise human writing.

## Code Style

- Prefer precise types (e.g. `NEBTreeSet` over `Vec` when assumed to be unique/unordered/non-empty)
- Consider crate structure when adding new code (does your shared type belong in `cabaret-types`)
