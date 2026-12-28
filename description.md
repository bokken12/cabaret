On a monorepo with 1,200 open changes home took 15 seconds, nearly all of it reading both sides of 79,000 files for the CRs they add.

What a change adds depends only on its base and tip, so it is now kept in a file per change in the repository's own directory for Cabaret, and found again only when either moves. Finding it reads a file's new side alone first, as few hold a CR. `cab home` takes 8 seconds the first time and 1.6 after.

Conflicts are looked for in the files that differ from a change's bases, as `docs/conflicts.md` has it, rather than by diffing each of its commits.
