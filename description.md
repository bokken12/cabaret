A `CR` was taken for the change's own whenever its line was in the diff, so reindenting around a parent's `CR`, swapping the lines about it or moving it to another file made it the child's, asking the child's owners.

Now a `CR` added on the same line of text as one removed anywhere in the change, whitespace around it aside, is taken for that one moved. Each removed accounts for one added, so a copy is still new, as is one reworded.

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
