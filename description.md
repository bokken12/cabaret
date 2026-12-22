`Cabaret::changed_files`, `review_files`, `workspace_files` and `diff_text` were called only by tests: the first three are `view_files` with its view fixed, and the last is `diff_page` drawn as text. The tests now call what frontends call, and the four are gone.

`view_files` answers in reading order rather than by path, which reorders one snapshot. Otherwise the test edits are mechanical.
