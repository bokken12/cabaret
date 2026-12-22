Switching a workspace overwrote an untracked file where the change being switched to had one of its own, and reported success. Where the two clashed as file and directory it failed instead, but only after moving the other files, with HEAD left on the old change.

Both are now refused before anything is written, whether or not dropping uncommitted changes is allowed. It is an error rather than a safeguard, as `git switch` has it: the file is to be moved or deleted first.

Ignored files are still overwritten, as git does.
