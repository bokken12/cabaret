A change as one of its lands left it can now be marked reviewed, in the web UI, the VS Code extension and with `cab change mark --land <commit>`. Before, it could only be read, so review left when a permanent or reopened change moved on could never be finished.

Such a mark names its land and counts there only. It leaves the current version's review alone, and marks of the current version never clear a landed one. While a change is archived where its latest land left it, the two are the same version and share their review.

Two kinds of mark count toward a land without naming it: those that fold before it, and those of the very tip that landed, as from a device yet to hear of the land.
