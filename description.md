Two devices that rebased a change with conflicts each wrote their own merge commit, differing only in author and time. Work on top of the two then had no common base, so git made one up by merging their parents again, with conflict markers worded unlike either side's. If one device resolved a conflict the other had left alone, syncing raised a new conflict there, with markers nested in markers.

The merge a rebase makes takes nothing from whoever asks for it, so it is now written as `cabaret`, at the time of its later parent. The same rebase made twice is one commit, and resolutions on top of it merge as edits to it. Resolving is a commit of its own, so it keeps its author.

- `git log` no longer says who ran a rebase, or when.
- Merges made by sync, and by creating a change on several parents, go through the same function and so are by `cabaret` too. Two devices syncing the same pair now write one commit as well. They cannot put its sides in opposite orders: origin would have to have held each side in turn, and it only fast-forwards, so the later would contain the earlier. That settles the TODO and the open question about it, which are gone.
- The messages keep naming changes by id: a title may differ between devices, and then so would the commit.
- Devices whose merge drivers disagree, as with different versions of mergiraf, can still write different trees.
