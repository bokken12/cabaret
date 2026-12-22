Switching a workspace overwrote an untracked file where the change being switched to had one of its own, and reported success. Where the two clashed as file and directory it failed instead, but only after moving the other files, with HEAD left on the old change.

Both are now refused by a safeguard, `overwrites-untracked`, which names the files. Allowing it deletes those files and switches; other untracked files are kept either way. It is apart from `uncommitted`, so allowing tracked changes to be dropped does not drop untracked files too. VS Code offers the override as it does for any safeguard.

Ignored files are still overwritten, as git does.