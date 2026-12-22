A change could read "land" as its next step, and land, with `CR`s left in it: neither the next step nor landing looked at them.

While a change adds any `CR` or `XCR`, its next step is now to fix them. This comes before requesting review, endorsing, adding owners, rebasing and landing. The one thing ahead of it is files you have yet to review, when the `CR`s ask someone else. `CR-soon` and `CR-someday` do not count.

The inbox says just "fix CRs", as only those asking you bring a change there for them. The change's page and the outbox say whose they are to fix, as in "CR fixes by alice@example.com".

Landing with any left is refused by a new safeguard, `unfixed-crs`, which can be allowed past. The review check sent to the forge fails for the same reason.

A `CR` inside a string that looks like a comment, as in a test of `CR`s, counts as one here just as it does in `cab change crs`.