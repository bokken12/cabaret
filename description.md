A commit pushed to a change while someone else lands or archives it no longer vanishes behind the archive. If the branch holds commits that neither the archived tip nor the change's parents have, the change counts as open. It then asks for review and lands like any other, with only the new commits in its diff. Landing or archiving it again closes it.

Nothing is written for this: it is read from where the branch is. A branch that git moved up to its parent after a merge therefore stays archived.

Sync used to skip the branches of archived changes. It now also takes one that was pushed past its archive on origin, even over a local branch from before the land.

Archives that do not record a tip (first-format logs, and pull requests closed unmerged) stay archived whatever is pushed, as before.
