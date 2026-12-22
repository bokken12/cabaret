The web UI showed the text pages with their tags as classes, so it looked like a terminal. It is now laid out from the page data for people who point as much as those who type:

- Home nests stacked changes, each row leading to its change from wherever it is clicked. A change with several parents sits under its deepest one and links the others.
- A change opens on its next step with a button to take it, over its description beside its facts and the controls that change them.
- File lists and diffs show what happened to each file and offer marking it reviewed.

Keys work as before, but their cursor shows only once one is pressed. Colors are variables, for a frontend with a theme of its own to replace.

In `cabaret-page`, `HomeGraph::forest`, `FileTree::entries` and `NextStep::phrase` give the structure text rendering used to work out for itself.