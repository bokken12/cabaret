Landing a stack took one command per change. `cab change land --change A..B` lands every open change after `A` that `B` is or lands through. It stops at the first that cannot land, and running it again continues.

`--change` is what says which changes to act on, one or a range, so `cab change rebase` takes its range there too: `--change A..B` replaces `cab change rebase A..B`, whose argument is now only ever the one parent to rebase onto.

Children land into their parents before those land in turn, so a stack gathers into its lowest change, and that alone lands in `A`: one merge there, one turn in a merge queue, and nothing in `A` until the rest is in. In exchange, the first parents of `A` list the stack, not each change of it.

A change with several parents cannot land until it has one. So what lands next is always the deepest change with one parent, chosen again after each land: the parents of a join land until it is left with one, and then it does. `Cabaret::next_to_land` says which, for other frontends to share.

It stops once a merge queue takes a change. A range has no `--dry-run`, since each land alters what the next would do.