Archiving a change left its pull request open, and unarchiving one left it closed. Exporting now closes and reopens it to match.

Before either, the change's tip is pushed to origin's branch. GitHub records a closed pull request as left where that branch is, so closing one short of the tip would read as the change having been pushed past, and open it again. GitHub also reopens nothing whose branch was deleted.

Only archiving and unarchiving done in Cabaret is exported. A branch can have several pull requests, and one of them merging archives the change, which says nothing of the others. Likewise a permanent change stays open when its pull request is closed on GitHub, which is not to be undone.

A merged pull request cannot be reopened, so more work on a change after its merge opens another, where before the merged one was edited. That holds for permanent changes too.
