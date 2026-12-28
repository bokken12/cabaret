Importing pull requests runs `git fetch` for each commit origin's branches do not bring, and each could start git's maintenance in the background while the rest of the sync went on. A sync once failed to find a commit just after such a repack. Whether that was why is unknown: repacking under readers has not reproduced it.

Those fetches no longer start maintenance, and a sync ends by running it instead, if due. gix's own fetches never do, so a server's clone would otherwise gather a pack for each.

A ref whose commit cannot be found is now looked for in the repository opened anew, and the error says whether it was there, to tell a commit that is gone from one gix lost sight of.
