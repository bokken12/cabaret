A folder on a files page linked to its diffs by naming every file under it, again for each folder around it. With 1,500 files in two folders the page came to 578 KB, and one link to 102 KB, more than the server takes, so opening a large folder answered "malformed request".

A folder now has a view of its own, `/folder?...&path=<folder>`. Its page also shows files moved out of the folder, as a pathspec matches either end of a rename. In the editor a folder's row still stands for just the files under it, which matters where they are then committed or discarded.

It is a view beside `/diff` rather than a folder among that one's paths because a diff can delete `a` and add `a/b`, and selecting the deleted file must not select the folder.

The editor's side is type-checked and its test suite passes, but no test there opens or selects a folder.