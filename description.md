Landing and archiving in VS Code each wrote out the same steps for the workspaces they leave with nothing to do: find them, offer to delete or keep them, leave this window's own for last. Both now go through `confirmCleanup`, and each keeps only what is its own.

The question and the reports used to name workspaces by id, which for a change's own workspace is the change's id. They now say "the workspace holding “title”", as deleting a workspace already did. So does the error for opening a file of a change as it landed.

This deletes workspaces and no test reaches it, since the choice is made in a modal dialog. The order is meant to be as it was: nothing is deleted for a queued land or a step declined, and this window's workspace goes last. That is what to check in review.