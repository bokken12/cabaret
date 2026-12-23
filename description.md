Two devices landing clashing work into a trunk had the second one's sync merge the trunks, commit the conflict markers and push them, saying nothing. A root was taken never to hold conflicts, so was never searched for them and no page showed them.

A root is now searched as any change is, in the files written by its commits that origin's branch lacks. Sync still commits a conflicting merge of a root, but does not push it until its conflicts are resolved, and says which files hold them. Its page gives resolving them as the next step. Until then, later syncs go on merging origin's work in, a change can only be rebased onto it by allowing a safeguard, and only a change that resolves the conflicts lands in it here.

Searching what origin lacks, rather than the latest commit alone, means that resolving some files or committing something else does not hide the rest. With no origin the latest commit is all that is searched. Markers pushed to a trunk with plain git go unnoticed.

`docs/conflicts.md` still says that a trunk is never considered conflicted; it is left for a human to reword.