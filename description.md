Home and the pages of a change now show in VS Code as the HTML the web UI is made of, in the colors and fonts of the theme. File diffs and review stay in the native diff editor.

- `cab config pages set text` goes back to text buffers; html is the default. Open windows take it up once reloaded.
- Pages share one panel, each in place of the last. Diffs open beside it and step back to it.
- Every key of the text pages works, and `?` lists them. The rest is there to click: a change's page has its controls and workspace buttons, the workspace page commits and discards by row, and right-clicking a change on home offers its commands.
- A page refreshes as the repository changes, but not under something being typed.

What an editor offers beyond a browser is `Host::Editor` in `cabaret-html`; a test holds its keys to those the manifest binds. Selecting several rows to act on at once is still only for text pages.

The web UI's keys to add an owner and a parent become `!oa` and `!pa`, as in the editor.