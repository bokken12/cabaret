A change's page and its tabs were read through a transaction per question, and one per file listed, so a write landing between them could leave the tabs counting something other than the list below, and each began by folding logs and reading refs again. They now share one, as `home` already did.

The workspace's files are still read from disk once for the list and once for its tab, which no transaction holds still.
