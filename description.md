Archiving records where the change was, in a second log format, so an archived change is read at that tip whatever becomes of its branch, and can be unarchived after the branch is deleted.

Format (`log/v2.rs`): `archive {tip}` and `unarchive` replace `set-archived`; every other line is stored as in the first format, whose pinned lines are untouched and which can no longer be written. A first-format `set-archived true` reads as a tip-less archive that the second format can neither store nor parse; such a change is at its branch as before.

- The archive's log commit takes the tip as a parent, so the commits travel with the log and a fresh clone can read an abandoned change.
- A change left archived by its log is at the recorded tip; open ones resolve as before (local, else origin's).
- `unarchive` reads the change at its branch again, and gives it back a local branch at the recorded tip if none is left here or on origin.
- A land records its land and its archive at the one revision. A merged or closed forge change archives at the pull request's head, which `import_forge` now fetches; a reopened one unarchives.
- An archived change stays where its archive left it: landing into an archived parent is an error whatever is allowed (so `land` no longer checks for unfixed parents, which with one open parent cannot arise), as is a rebase that would merge something.
- A workspace follows its change's local branch rather than the archive tip.

Worth knowing:
- Every write by this Cabaret is in the second format, a title edit as much as an archive, and an older Cabaret refuses to read such a log. Once pushed, that cannot be undone.
- Abandoned work is kept and fetched for as long as its log.
- Left as TODOs: a pull request pushed to after it is closed has devices record different tips for the one event; a head origin no longer has fails the sync; unarchiving onto a branch left behind the recorded tip takes the change back there.

The tip stays optional here.
