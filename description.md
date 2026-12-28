Sync made a local branch for every open change, and each went stale behind origin's until a force push turned it into a merge of what origin had dropped, pushed back over it.

Sync now makes none but for a workspace waiting on one, and deletes any branch that origin has all of, unless a workspace holds it, git is partway through an operation such as a rebase, or origin has deleted the branch. A change without a branch here is read from origin's, including whether it was pushed past where archiving left it, and one whose branch origin deleted stays where it was last seen.
