Add the second format of log commit, in which `mark` and `forget` each take a set of files rather than one, so marking many files at one revision is a single action. Commits are now written in it, naming it in their `format` file. Commits of the first format read as before, each of their marks and forgets converted to one on its single file.

Cabarets from before this cannot read any log commit written after it. Those built from `log-evolution` on say a newer Cabaret is needed; earlier ones fail to parse the first `mark` or `forget` they meet.
