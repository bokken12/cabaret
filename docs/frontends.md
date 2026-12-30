# Frontends

Cabaret hopes to support a number of different front-end interfaces for interaction, including but not limited to (in approximate order of priority):

- CLI
- VSCode Extension
- Web
- Zed Extension
- TUI

This raises a lot of questions for how exactly they should be architected to share the same look and feel. Ideally, most of the core logic lives separately and need not be rebuilt in frontends.

For the time being however, I believe the best path is not to be too religious here. They can share the same logical core and other components as is convenient, but each one can modify its presentation fairly independently to what is available for it.

Ideally any keybindings and approximate flows should be similar between formats, and if sufficient common patterns emerge we may be able to extract these out at the time, but not prematurely.

## What Each Is Built From

Everything shared is Rust. An arrow points from a crate to one it depends on, and `server` also calls `lib` directly:

```
   crates/cli       server/          vscode/
     (cab)          (web UI)       (TypeScript)
       │               │                │
       │               │           crates/node
       │               │            (Node-API)
       │               │             │     │
       │               └─────┬───────┘     │
       │                     ▼             │
       │                crates/html        │
       │         (HTML, URLs, forms, keys) │
       │                     │             │
       └──────────────┬──────┴─────────────┘
                      ▼
                  crates/lib
       (reads and writes the repository)
                      │
                      ▼
                  crates/page
      (what pages show, and it as text)
```

|                    | CLI            | Web                 | VSCode                                              |
| ------------------ | -------------- | ------------------- | --------------------------------------------------- |
| Pages              | text           | HTML                | HTML in a webview, or text if configured            |
| Diffs              | unified diff   | HTML                | the editor's own                                    |
| Acts through       | `lib` directly | forms from `html`   | forms from `html`, and commands calling `lib`       |
| Asks for input     | arguments      | pages from `html`   | the editor's inputs and pickers                     |
| Keys               | none           | `keys.js` in `html` | `keys.js` on HTML pages, the manifest's elsewhere   |
| Calls changes by   | id             | title               | title                                               |
| Reaches workspaces | yes            | no                  | yes                                                 |

- `page` holds what each page says as data, such as a change's next step or the graph of changes at home. `lib` fills it in from the repository.
- `html` draws that data for both the web and VSCode. It is told which of the two is its host, since an editor can offer commands that a browser cannot.
- `server` adds what a website needs: requests, sign-in, and a schedule for syncing.
- `vscode` adds what an editor has: native diffs, pickers, `CR` highlights, and opening workspaces.
