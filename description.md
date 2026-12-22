Adding or switching a workspace wrote the files of the change's tip while pointing HEAD at its branch. For an archived change those can differ: its tip is where archiving left it, and git may since have moved its branch on within its parent. The new workspace then showed the parent's later work as undone locally. Both now write the files the branch is at.

Stacked on "Switching a workspace keeps untracked files", whose check has to look at the same revision.
