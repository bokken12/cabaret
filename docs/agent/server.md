# Server

The server in `server/` is the host `monorepo-deployment.md` describes: it keeps one clone synced and serves the web UI from it. It adds no behaviour of its own. Review logic, page content and sync are the core's; the server schedules them, says who is asking, and writes pages as HTML.

## Shape

- **One process of blocking threads.** A sync thread, and a few workers answering HTTP. The core blocks, so a request is a call into it.
- **The sync loop** runs `Cabaret::sync` at start, every interval, and soon after any write from the web UI. A failed sync is logged, shown at the foot of every page, and retried. If the loop itself dies the process exits, so that nothing is served by a server that has stopped syncing.
- **Pages** are the core's `Page`s, which are data: `cabaret-html` writes them as HTML, as `Page::text` draws them for the CLI and editors. Clicking anywhere on a row follows it, and `keys.js` moves a cursor over the rows for whoever prefers keys. A URL parses into a `View`, and links are written from the same type. A change is named in the query, since its id may hold slashes.
- **`/exports`**, which nothing links to, shows what syncing lately wrote to the forge, over what the next would write. The former is kept in memory, so a restart forgets it; each export is also logged.
- **Actions** are forms posted to `/act`, each parsed into an `Action` that is one call into the core. One refused by safeguards shows them and offers to proceed with them allowed. Marking carries the tip the reader was shown. Only forms posted from the server's own pages are taken. One posted to `/act-each` is a `Sequence`: the same done to each change selected at home, in turn, stopping at the first that is refused or left with conflicts. Proceeding goes on from there, and allows only what refused that change.
- **Who is asking** is an `Actor` chosen per request, which the core then attributes and authors writes by and renders pages for.
- **No workspaces.** Whoever a server answers is not at its device, so its pages are rendered for an `Audience` elsewhere: home has no workspaces section, and a change shows neither its workspace nor what is uncommitted there. An app serving the same pages on someone's own device would render them for an audience here and keep all three.

## Configuration

All of it comes from flags or the environment, so that nothing of a deployment lives in this repository. `cabaret-server --help` lists it.

| Environment | Meaning |
| --- | --- |
| `CABARET_REPO` | The clone to sync and serve. It needs an origin. |
| `CABARET_SYNC_INTERVAL` | Seconds between syncs, 60 unless told. |
| `CABARET_LISTEN` | Address to serve on, `127.0.0.1:8137` unless told. |
| `CABARET_AUTH` | `local` or `github`; see below. |
| `CABARET_GITHUB_CLIENT_ID`, `CABARET_GITHUB_CLIENT_SECRET` | The OAuth app to sign in through, for `github`. |
| `GITHUB_TOKEN` | What forge import authenticates with, as for `cab sync`. Leave it out to use git's credential helpers, as a GitHub App must: its tokens last an hour, and a helper can make each when asked. |

What syncing exchanges with the forge is the clone's own setting: `cab config forge-sync set import` there. `import-export-all` also exports everyone's changes; `/exports` shows what that would do before it is set. Whether it posts the review check is another: `cab config forge-check set true`.

## Who Is Asking

- **`local`**: nobody is asked. Whoever reaches the server acts as the clone's git identity. This is for running it on your own device, bound to localhost. It answers only when reached as `localhost` or by address, so that another site's page cannot point a name of its own at it.
- **`github`**: people are met with a page to sign in with GitHub from, and act as `github:<login>`, the identity forge import writes. The OAuth app's callback URL is the server's `/sign-in`. GitHub never calls the server; the browser carries the answer back. No scope is asked for.

Sessions are kept in memory, so a restart signs everyone out, and last a week. Anyone with a GitHub account who can reach the server can sign in: the network is what keeps strangers out.

## Not Yet

- Syntax highlighting and a diff that reads like an editor's. The diff page is plain lines for now.
- Live updates. Pages are as of when they were loaded.
- `cab` serving the web UI locally, rather than running `cabaret-server` with `local`.
