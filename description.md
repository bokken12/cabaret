Rendering home reads every change's log, and folded each from its first commit every time, though few have been written to since the last render.

Now what a log folds to is kept by the commit it ends at, beside the merge bases and diffs. A write to a log moves its end, so only that one is folded again. Whether an archived change was since pushed past depends on branches besides, so is still worked out each time.

On a repository of 1,378 open changes and 1,239 logs, home for the owner of 43 goes from 0.41 seconds to 0.25, and for the owner of 5 from 0.28 to 0.12.