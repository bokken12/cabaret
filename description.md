When a forge squashes a change, those built on it lose the history they shared with it, so rebasing them may bring extra conflicts and more to review. Cabaret is to say so each time. Only `cab sync` did. The server dropped it, and so did the editor's background sync, each of which may be the one device importing from the forge.

The server now logs it and the editor shows a warning, in the same words, the editor by title.

Two gaps are left. Only the device that imports a land learns that it was squashed, so with a server importing for everyone it is said in the server's log alone. And landing from Cabaret syncs too, but still drops what that sync found.

No test covers the wording or the warning.