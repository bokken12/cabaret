VS Code went through the changes selected on home in the order shown. The HTML page shows a change with several parents under one of them, so perhaps above another: landing stopped at it, and rebasing took in a parent that was itself yet to be rebased.

Every sequence now goes parents first, and archiving in reverse of that. Landing goes as `cab change land --change A..B` does, by `Cabaret::next_to_land`: children into their parents, and those of a join until it is left with one.

Landing also stops once a merge queue takes a change. It went on before, so could land the next change into the one queued, and delete the workspace of a queued change open in the window.