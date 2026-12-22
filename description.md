With `forge-sync` off, which is how it starts and how everyone but the importing device is meant to have it, landing a change that has a pull request always ended in an error. GitHub merged it, but the sync that followed imported nothing, so landing said "syncing has yet to record; sync again", which no sync here would. The children's parents were not fixed either, as that comes after a land that succeeded.

Landing now imports its own pull request, merged or queued, whatever `forge-sync` says. Syncing imports each pull request by the same code. The importing device writes the same commits for the same events, so both having them is fine.

Where that import brings a new endorsement, as when someone approves just before the change is queued, landing weighs opening it to review by all, as a sync does. The sync that follows would find nothing new in it.

Stacked on "Landing on the forge merges into the change's parent" for the stand-in GitHub its test lands against. Nothing here was run against GitHub itself.