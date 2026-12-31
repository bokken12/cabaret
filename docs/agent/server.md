# Server

The server in `crates/server` is the host `monorepo-deployment.md` describes: it keeps one clone synced and serves the web UI from it. It adds no behaviour of its own. Review logic, page content and sync are the core's; the server schedules them, says who is asking, and passes on what the UI asks. `architecture.md` has why.

## Shape

- **One process.** A sync thread, and an async one for HTTP that hands each request to one of a few blocking workers, since the core blocks.
- **The sync loop** runs `Cabaret::sync` at start, every interval, and soon after any write from the web UI. A failed sync is logged, shown on `/exports`, and retried; the UI says how old what it shows is. If the loop itself dies the process exits, so that nothing is served by a server that has stopped syncing.
- **The UI** is the built files of `ui`. A release holds its own, built along with it by `build.rs`, so that the binary is all there is to deploy; other builds read `ui/dist`. Every page's URL answers with the same document, and the UI reads the URL.
- **Calls** are posted to `/api/<name>` as JSON, each answered by `cabaret-api`. Only those from the server's own pages are taken. What needs the user's device, such as committing, is not among those it can be asked for.
- **`/exports`**, which nothing links to, shows in plain text what syncing lately wrote to the forge, over what the next would write. The former is kept in memory, so a restart forgets it; each export is also logged.
- **Who is asking** is an `Actor` chosen per request, which the core then attributes and authors writes by and answers for. A call can ask to be answered as someone else, to see what they see; it can then change nothing.
- **No workspaces.** Whoever a server answers is not at its device, so the core answers for an `Audience` elsewhere, leaving out where changes are checked out and what is uncommitted there. An app serving the UI on someone's own device would answer for an audience here and keep both.

## Building

`pnpm install`, then `cargo build --release -p cabaret-server`. That takes Node and pnpm, which running it does not.

## Configuration

All of it comes from flags or the environment, so that nothing of a deployment lives in this repository. `cabaret-server --help` lists it.

| Environment                                                | Meaning                                                                                                                                                                                      |
| ---------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CABARET_REPO`                                             | The clone to sync and serve. It needs an origin.                                                                                                                                             |
| `CABARET_SYNC_INTERVAL`                                    | Seconds between syncs, 60 unless told.                                                                                                                                                       |
| `CABARET_LISTEN`                                           | Address to serve on, `127.0.0.1:8137` unless told.                                                                                                                                           |
| `CABARET_AUTH`                                             | `local` or `github`; see below.                                                                                                                                                              |
| `CABARET_GITHUB_CLIENT_ID`, `CABARET_GITHUB_CLIENT_SECRET` | The OAuth app to sign in through, for `github`.                                                                                                                                              |
| `GITHUB_TOKEN`                                             | What forge import authenticates with, as for `cab sync`. Leave it out to use git's credential helpers, as a GitHub App must: its tokens last an hour, and a helper can make each when asked. |

What syncing exchanges with the forge is the clone's own setting: `cab config forge-sync set import` there. `import-export-all` also exports everyone's changes; `/exports` shows what that would do before it is set. Whether it posts the review check is another: `cab config forge-check set true`.

## Who Is Asking

- **`local`**: nobody is asked. Whoever reaches the server acts as the clone's git identity. This is for running it on your own device, bound to localhost. It answers only when reached as `localhost` or by address, so that another site's page cannot point a name of its own at it.
- **`github`**: people are met with a page to sign in with GitHub from, and act as `github:<login>`, the identity forge import writes. The OAuth app's callback URL is the server's `/sign-in`. GitHub never calls the server; the browser carries the answer back. No scope is asked for.

Sessions are kept in memory, so a restart signs everyone out, and last a week. Anyone with a GitHub account who can reach the server can sign in: the network is what keeps strangers out.

## Not Yet

- `cab` serving the web UI locally, rather than running `cabaret-server` with `local`.
