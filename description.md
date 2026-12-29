Rendering home asks which files a change touches many times over: to say whether it has code, whose review it waits for, what obligations ask and where conflicts are. Each asked by diffing the same two trees again. On a repository of 1,378 open changes, that was 484 diffs of 93 distinct pairs, at 3 milliseconds each.

Now a store keeps the list of files that differ between two trees, beside the virtual merges it already kept. It is only paths and how each changed, not contents, and as trees never change, neither does the list. Pathspecs narrow a kept list rather than having one of their own.

Home for the owner of 43 of those changes goes from 2.9 seconds to 0.9, and for the owner of 5 from 1.0 to 0.6. The first after starting goes from 5.2 to 1.9.

Nothing is ever dropped, which a TODO notes.