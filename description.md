Code motion only: no behaviour change and no test expectation changes.

Review logic was split between `transaction/branch.rs` (obligations, `asked`, the low-level diffs) and free functions at the bottom of `lib/cabaret.rs` (`reviewing`, `review_diffs`, `unreviewed`, `review_safeguards`, `review_left`, `left_to_review`, `open_to_all`, `carry_review`). It now lives in `transaction/review.rs`, as `impl Branch` and `impl Transaction` blocks plus two free functions that take `&mut Metadata`.

Not pure motion:
- The low-level `Branch::review_files`/`review_diffs` are renamed `unread_files`/`unread_diffs`, so that `review_diffs` names only the per-reviewer question.
- `landing_parent(txn, id)` becomes `Metadata::landing_parent()`.
- `parent_bases`, `merged`, `changed_files_from` and `text` in `branch.rs` become `pub(crate)`.

`git diff --color-moved` shows the rest as moved.
