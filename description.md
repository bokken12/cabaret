Only the CLI draws pages as text now, and it prints them plainly, so `Text` becomes a `String`: tags, targets, folds, the cursor and tabs go, as do line diffs, which the CLI prints itself. `HomeNode::blocked` goes too, having only picked a tag.

What the CLI prints is unchanged. Tests that read page data through tags and targets now read the data.