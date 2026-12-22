Two pull requests from one branch, as when one is closed and another opened later, were folded as one. If their base branches differ, the forge was taken to say both, which no change exporting to it can match, so every sync edited the pull request again. And the one edited was whichever GitHub listed first for the branch, which could be the closed one.

A change is now compared with its latest pull request alone, and exports edit that one by the number its events record. Where all of a log's events are from before formats recorded one, the pull request is still found by its branch.

Look at what "latest" means: the highest number, so the one opened last. An older one reopened after a newer was closed is not exported to.

- An event that does not say its pull request is taken for the latest one's. Leaving it out would lose the opening of one whose early events are in an old format, and with it the title and base to compare with.
- `ForgeExport::exists` becomes `to`, which holds the number.