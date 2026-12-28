A quiet change's branch is deleted on origin, so what counts as quiet has to leave out anything still in use. Commits pushed to a pull request after it was closed unmerged went unseen, as nothing said where closing left the branch, and so did comments, which change nothing in a change.

The import now records where a closing left the head, and each comment on a closed pull request as an event without actions. A branch is deleted only if it is exactly where its log says archiving left it. The archive's commit takes each such branch as a parent and names it, so that git alone can bring it back.
