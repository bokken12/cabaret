Review left on a landed version leaves the inbox 30 days after the land, or after the viewer last marked a file of it, whichever is later. Nobody has to clear follow review they will never get to, and home no longer diffs every change ever landed on each render. The change's own page still lists it, so it can still be found and finished.

The number of days is `quiet-days` in `.cabaret/config.toml`, read from the trunk so that it is the same for everyone. Zero keeps landed review off home entirely. A Cabaret from before this change refuses a config that sets it, as it does any setting it does not know.

A land made through the forge can be logged twice, by whoever asked for it and as the forge's event. It now counts as one land.
