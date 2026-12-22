When origin's history was rewritten under a branch that could not follow it, because of unpushed commits or an unclean workspace, only the first sync noticed. Its fetch had already moved the tracking ref that tells a rewrite, so the next sync, as an editor makes in the background, merged the dropped history back and pushed it to origin.

A branch left apart over a rewrite now has its tracking ref put back to what was last seen, so every sync says the same until the branch is fixed or its workspace is clean. Until then `origin/<branch>` reads as the older commit.

Two ways to miss a rewrite remain, noted in the `TODO-someday`: another tool fetching it first, and a sync that fails between its fetch and reaching the branch.