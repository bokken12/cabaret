HTML pages in VS Code drew Land and Archive as web forms. The extension then parsed the form, matched the action's name against a list kept by hand, and ran its own command instead. Renaming an action would have missed the list without a word, and landed with no confirmation and no offer to delete the workspace.

In the editor those buttons now name the extension's command directly, as "Add parent" does, and the list is gone. The browser's forms are unchanged. The Archive button also shows its key, `!a`, where hints are on.

"Archive" and "Unarchive" still run one command that toggles whatever the state then is, so a stale page can do the opposite of its label.