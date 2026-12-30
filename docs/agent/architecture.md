# Architecture

Cabaret is a Rust core that knows everything about changes and review, and a TypeScript UI that knows everything about showing them. A small typed API sits between the two. The same UI runs in a browser and in VS Code.

```
cabaret-lib     repository, logs, review rules, sync
    │
cabaret-api     requests and responses, and the TypeScript types generated from them
    │
    ├── server ── HTTP ────────── browser ──────────┐
    │                                               ├── ui: one React app
    └── node ──── extension host ── webview ────────┘

cabaret-cli     calls cabaret-lib directly
```

## Why

Cabaret's main surfaces are both web pages: a site served to a team, and a webview in VS Code. They should be equivalent, they need rich interaction (a cursor, selections, chords, dialogs, folds), and they are to have diffs of their own in time. That is what the browser ecosystem is good at.

Git is what it is bad at. Reading a large repository fast needs `gix`, as `stack.md` says, and the review rules belong with what reads it, where the CLI shares them.

So the line goes between deciding and presenting.

## The Line

**Rust decides.** What a change's next step is, who owes review, what is in the inbox and in what order, which files and hunks a view diffs, which actions a viewer may take now, what safeguards refuse.

**TypeScript presents.** Layout, wording of controls, keys, dialogs, URLs, cursor, selection, folds, highlighting.

Two tests for where something goes:

- If the CLI would need it too, it is Rust's.
- If getting it wrong could let someone land or mark what they should not, it is Rust's.

The UI never works out whether an action is allowed. A page carries the actions on offer, and the UI chooses where to put them and what key presses them. The core still checks when one is performed, since the page may be stale.

## The API

`cabaret-api` defines every request once. Each kind of request names its response:

```rust
trait Query { type Response: Serialize; }

struct GetChange { change: ChangeId, land: Option<RevisionId> }
impl Query for GetChange { type Response = ChangePage; }
```

From these are generated the TypeScript types, and a map from each request to its parameters and result, so that a call is checked at both ends:

```ts
call<K extends keyof Api>(kind: K, params: Api[K]["params"]): Promise<Api[K]["result"]>
```

There are three kinds of request, as separate types:

| | | Served by |
| --- | --- | --- |
| `Query` | Reads: home, a change, its files, diffs, people | Everything |
| `Act` | One `Action`, or the same one to each of several changes, with the safeguards allowed | Everything |
| `Local` | What needs the user's device: workspaces, committing, discarding | Only a process on that device |

The hosted server has no route for `Local`, so that reaching someone's workspace through it is not refused but inexpressible.

Rules for what crosses:

- **JSON, parsed at the edge.** Requests become precise Rust types before anything looks at them. An id that does not parse, an unknown field, or an empty set where one may not be empty is refused there.
- **Responses are whole.** One request answers one page, names of the changes it mentions included. Rendering never calls back for more, and never causes a request per row.
- **Data, not presentation.** No HTML, keys, labels or URLs. `NextStep::Rebase { parents }`, not "rebase onto main".
- **Refusal is an answer.** Performing an action gives either what was done or the safeguards that refused it. Errors are for what went wrong.
- **Ids are distinct types** in TypeScript too, so that a `RepoPath` cannot be passed as a `ChangeId`.
- **Whom to view as is part of the request**, not a cookie or a differently opened repository.

The generated file is committed, and CI fails if generating it again changes it.

The API is private: it serves only the UI built with it, and may change in any commit. Scripts and agents have the CLI.

## Transports

The UI is written against one interface, with an implementation for each place it runs:

```ts
interface Backend {
  call: Call;                           // Query and Act
  onChanged(listener: () => void): Unsubscribe;
  device?: Device;                      // present only on the user's own device
}
```

`Device` holds `Local` requests and what an editor can do, such as opening a file or a native diff. It is there or it is not, and the UI shows workspaces accordingly. No method is stubbed out where it makes no sense.

### HTTP, for the browser

The server answers `POST /api`, and otherwise serves the UI's static files, embedded in its binary. Node builds those files but does not run in the deployment, which stays one executable. The checks made today on who is asking and where from remain.

`cab` can later serve the same UI locally from the same crate, with `Device` present.

### NAPI, for VS Code

The webview posts a message to the extension host, which passes it to the add-on. The add-on is a few functions taking and returning JSON over the same handlers. Extension code calls them through the same generated types, so the string is never seen by anyone writing a feature.

A local server would unify the transports, but needs starting, stopping, a port, authentication and version matching, for the reasons `vscode.md` chose NAPI. As the UI sees only `Backend`, that choice can be revisited without touching it.

## The UI

One package, `ui/`, with an entry point for each host. React, with Vite to build it.

- **State** from the core is a cache of queries, never edited in place. An action is followed by refetching what is on screen.
- **Changes elsewhere** arrive as "something moved", and the UI refetches. It is not told what: nearly everything is a function of refs, and the core already caches by them. The server sends this over server-sent events when a sync or an action moves a ref; the extension sends it from its file watchers.
- **URLs** are the UI's, and keep the form they have now, so links already shared go on working. The webview uses the same routes, which it saves to restore itself.
- **Keys** are the UI's, on every page in both hosts, from one list which also makes the buttons' hints and the `?` menu.
- **Theme** is a set of CSS variables, which VS Code's own colors fill in the webview.

### Diffs

Rust says which files a view diffs, between which revisions, and in what hunks. The UI draws them, with `@pierre/diffs` behind a component of our own: it is built on Shiki, handles long files, and allows content between lines, but its API is still moving.

Whole files are fetched only to expand context. They are named by revision and path, so they never change and can be cached forever.

VS Code keeps its native diffs for now, since they can be edited in place and have go-to-definition. The page's own diff is built for the browser first. Whether it should replace the native one is a question for once it can be tried.

## The Extension

The extension becomes a host for the UI, and what VS Code alone can do:

- Opening the webview, and relaying its requests.
- Native diffs, with the keys bound on them, and `CR` highlights.
- Palette commands. With a page open these are passed to the UI, which knows its cursor and selection, so each is written once. From a native diff they act on its change, with VS Code's own prompts.

## The Server

- Auth, sync scheduling and exports stay as they are.
- The sign-in, view-as and exports pages move to the UI, over a few requests that are the server's own rather than the core's.
- `tiny_http` with eight blocking workers cannot hold a connection open per tab for events, so it is replaced by `axum`. The core goes on blocking, on threads set aside for it.
- Each response names the build it came from. A tab from an older build reloads on its next navigation, so as not to lose what is being typed.

## What Goes

- `cabaret-html`, with its scripts.
- Forms as the encoding of actions, notices in cookies, and pages fetched to find a button in.
- Most of the NAPI surface, and the hand-written conversions for it.
- `Host::{Browser, Editor}` in Rust.

`cabaret-page` stays, as what queries answer with. The CLI goes on drawing it as text.

## Testing

- **The API**, in Rust: expect tests of the JSON for a repository in a given state. These take over what the server's page and action tests check of behaviour.
- **The UI**, in TypeScript: components against a fake `Backend` answering with responses recorded by those tests, so the two cannot drift.
- **End to end**: a few flows in a real browser against a real server, and in VS Code as now. Enough to show that the parts meet.

## Costs

- Two languages for most features, and a generation step between them.
- TypeScript trusts responses to be what their types say. Both ends come from one build, except in an old tab, which the build check catches.
- Some precision is lost crossing over: a `NEBTreeSet` arrives as an array known only to be non-empty. Rust checks everything sent to it, so this can mislead the UI but not the core.
- Pages need JavaScript, and first load is a bundle rather than a document.
- Building the server needs Node and pnpm, which the deployment's playbook must provide.

## Alternatives

- **HTML from Rust**, with htmx or similar. The least to build, and right if pages were mostly to be read. But every interaction beyond a link or a form needs script that finds its meaning in markup, and rich diffs need a TypeScript component regardless.
- **Rust in the browser**, with Leptos or Dioxus. One language and no generated types. But diff viewers, highlighters and components are TypeScript's, and the extension still needs some.
- **A server in TypeScript**, over the NAPI add-on. One way into Rust, and types shared between browser and server. But browsers cannot load an add-on, so HTTP remains, with Node added between it and Rust and in production.
- **Tauri** is a shell for desktop apps, not a way to write a UI. It would be a third transport, if Cabaret ever wants an app of its own.
- **A native UI**, as GitButler is building with GPUI beside its web one. Fast, but runs in neither a browser nor VS Code.
- **Svelte or Solid** rather than React. Either would do. React has the larger choice of components, `@pierre/diffs` among them.

## Getting There

One change, since two UIs side by side would each need every fix. Within it, in order of what could prove the design wrong:

1. The API and its generated types, with home as the first query.
2. Home in both hosts, with its keys, selection and one action. This tries both transports, the webview's content security policy, theming and bundling.
3. The change and file pages, and the remaining actions.
4. The browser's diff page.
5. The server's own pages, live updates, and deleting what goes.

## Open Questions

- **Prompts from a native diff.** Creating a change from one could keep VS Code's input box, as above, or open the page with its dialog. The first keeps the reader in place; the second leaves one implementation of each prompt.
- **Right-click menus.** The extension has them and the site does not. Drawing them in the UI gives both the same menu, though not a native one in VS Code.
- **What generates the types.** `ts-rs` is the first to try, for being only a derive. It must give ids distinct types and carry each request's response; if it cannot, GitButler generates its own from JSON schemas.
