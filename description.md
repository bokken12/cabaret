Reads review obligations from a change's own tip and acts on them.

Branch::asked reads .cabaret/roles/<name> and each .cabaret/obligations.toml governing a changed file, with inheritance, and says who is still asked to review which files, apart by blocking and follow.

- Landing is refused, under the existing Unreviewed safeguard, while a blocking obligation is unmet. Follow obligations never refuse it.
- Someone who is not an owner is offered, by review, diff and mark, exactly the files obligations still ask them for, and only once the change is up for review by all. Before, they were offered every file.
- Home lists a change under Review for those it asks.
- The next step is to request review while those awaited are not yet asked at the change's stage.