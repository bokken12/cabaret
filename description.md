Landing a stack took one command per change. `cab change land A..B` lands every open change after `A` that `B` is or lands through into `A`, parents first. It stops at the first that cannot land, and running it again continues.

Parents go first because landing a change puts its children on what it landed into. Each change so lands in `A` by a merge of its own, a change with several parents can land once they have, and wherever it stops `A` holds whole changes, each with all it builds on.

It stops rather than land a change into anything but `A`, as when a parent is permanent or outside the range. It also stops once a merge queue takes a change, as the next cannot land until that one has. It has no `--dry-run`, since each land alters what the next would do.