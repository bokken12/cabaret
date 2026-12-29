Cloning a submodule leaves it at its default branch with no files until it is checked out. When syncing was interrupted there, as by closing the editor, Cabaret took the submodule for one someone had moved:

- The workspace counted as having uncommitted changes, so syncing no longer brought it level with origin.
- `cab change commit` recorded a bump to that commit, which nobody had asked for.

One with neither an index nor files is now no change, and is checked out when the files of its workspace are next written.