On a monorepo with 1,200 open changes home took 15 seconds, nearly all of it reading both sides of 79,000 files for the CRs they add, then diffing every commit of the viewer's own changes for conflicts.

A file's new side is now read alone, and compared only if it holds a CR. The CRs between a base and a tip, and the files a commit wrote, never change, so both are kept while the repository is open, as virtual merges were. Home finds what it lacks of them on every core. That takes it to 2.5 seconds at first and 1.3 after.
