The free functions about review at the bottom of `cabaret.rs` become `impl Change` in `lib/src/review.rs`, with `carry_review`, which takes two changes, beside them. `Transaction` and `Change` keep the mechanism; `review.rs` holds the policy. No behaviour change.

Not pure motion:

- `reviewing(change)` is `Change::up_for_review_by`, apart from the field `reviewing`.
- `Change::review_diffs` in `transaction/change.rs`, what differs since someone's marks, is `unread_diffs`, so that `review_diffs` names only what they are asked to review. It takes the reviewer, as every caller passed that reviewer's marks, so `Reviewed` and `Change::reviewed` go. `review_files` is `unread`, a set of paths.
- `landing_parent` is a method in `transaction/change.rs`, and returns a reference.