Log format v2, with everything the archiving stack needs to store, since a format is frozen once written. Nothing reads the new data yet.

- `archive {tip}` and `unarchive` replace `set-archived`. The archive's commit takes the tip as a parent. The tip is null where whoever wrote it did not know it: a pull request closed unmerged, or an archive read from v1.
- A land's commit also takes the landed revision as a parent, which a squash otherwise leaves unreachable once the branch goes.
- A mark can name the land it is review of.

**Before landing:** every write by this Cabaret is v2, and an older one refuses to read such a log. Upgrade every device and server, then land. Until then, don't run this stack's `cab` against this repository.
