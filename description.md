`cab change owners show`, `cab change parents show` and `cab change parents set` were in the help and in completion, but only failed with "not implemented yet". Now they work:

- The two `show`s print one owner, or one parent's id, per line.
- `parents set` replaces the parents in one transaction, refusing what `parents add` and `parents remove` do. It judges only the parents it leaves, so it can move a change from a parent onto that parent's child, where `add` would refuse. As the parents it adds are counted first, it refuses over the base only when dropping a parent moves it.

`make-permament`, a misspelt alias of `make-permanent`, is gone.

XCR(joel): I'd rather implement these than remove them? (except for the misspelling)
claude: done, all three.