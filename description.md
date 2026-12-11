Landing records itself in the landed change's log: a new action, `land`, holding the revision the change landed at, the bases that was then measured against, and the commit that landed it in its parent. It is the third log format, read from the second by conversion.

A change's metadata keeps its latest land, which `cab change show` shows as "Landed at". Landing a change its parent already holds makes no commit, so records none; a dry run writes nothing.

The log commit takes the land's commit as a parent, which keeps the tip and bases with it.