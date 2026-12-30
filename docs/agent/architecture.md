# Architecture

Cabaret is a Rust core that knows everything about changes and review, and a TypeScript UI that knows everything about showing them. A small typed API sits between the two. The same UI runs in a browser and in VS Code.

```
cabaret-lib     repository, logs, review rules, sync
    │
   API          typed requests and responses, shared by both
    │
    ├── server ── HTTP ────────── browser ──────────┐
    │                                               ├── one UI
    └── NAPI ──── extension host ── webview ────────┘

cabaret-cli     calls cabaret-lib directly
```

This doc settles where the lines go and why. How each piece is built is only a leaning until it has been tried, and is marked as such: expect building it to change those parts, and change them here when it does.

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

The UI does not work out for itself whether an action is allowed: the core tells it what is on offer, and checks again when an action is performed, since the page may be stale.

## The API

What matters of it:

- **Typed at both ends, from one definition.** The TypeScript types are generated from the Rust ones, so that changing one breaks the build of whatever used the other. Whatever is on the wire is seen only by the code that carries it.
- **Parsed at the edge.** Requests become precise Rust types before anything looks at them.
- **Data, not presentation.** No HTML, keys or labels.
- **A page takes few requests.** Never one per row, as `web-performance.md` explains.
- **What needs the user's device is kept apart.** Workspaces, committing and discarding should not be something the hosted server could be asked for at all, rather than something it refuses.
- **Private.** It serves only the UI built with it, and may change in any commit. Scripts and agents have the CLI.

Leanings: JSON on the wire, a request type for each thing asked that names its response, and an existing crate such as `ts-rs` to generate types. How requests are divided up, and what each returns, should follow from what pages turn out to need.

## Transports

The UI does not know which transport it runs over. What differs between hosts, such as opening a file in an editor, it is given or not given, rather than given a stub.

- **The browser** uses HTTP, from the Rust server, which also serves the UI's built files. Node builds those files but does not run in the deployment.
- **VS Code** uses NAPI, through the extension host. A local server would unify the transports, but needs starting, stopping, a port, authentication and version matching, for the reasons `vscode.md` chose NAPI. If NAPI proves the more awkward, this can be revisited without the UI noticing.

`cab` may later serve the same UI locally.

## The UI

One package that both hosts load, in React. Behaviour is shared by default: a page, key or action exists in both hosts unless one cannot support it.

The UI draws its own dialogs, pickers, prompts and menus, right-click menus included, rather than using VS Code's. Each is then written once and the same in both hosts, and can show more than a native one has room for. Looking native to VS Code is worth little beside that.

Leanings:

- Data from the core is a cache, refetched after an action or when told something moved, rather than edited in place.
- URLs keep the form they have now, so links already shared go on working.
- Page keys are handled by the UI in both hosts, from one list.
- Colors are CSS variables, which VS Code's own fill in the webview.

### Diffs

Rust says what a view diffs, and the UI draws it. The leaning is to draw with `@pierre/diffs`, behind a component of our own since its API is still moving.

VS Code keeps its native diffs for now, since they can be edited in place and have go-to-definition. The page's own diff is built for the browser first. Whether it should replace the native one is a question for once it can be tried.

## The Hosts

**The extension** becomes a host for the UI, along with what VS Code alone can do: native diffs and the keys on them, `CR` highlights, and palette commands. Where a command and a page do the same thing, it is written once, in the UI: a command that has something to ask, even one run from a native diff, brings up the UI to ask it.

**The server** keeps its auth, sync scheduling and exports. Pages it writes itself move to the UI. Telling open tabs of changes likely means holding a connection for each, which `tiny_http` and its few blocking workers are not suited to; `axum` is the likely replacement. A tab left open across a deployment must notice that its UI is old.

## What Goes

HTML written in Rust, and what exists to work around it: forms as the encoding of actions, notices in cookies, pages fetched to find a button in, and rendering that branches on its host. Much of the NAPI surface should go with it.

`cabaret-page` stays in some form, since the CLI draws it as text.

## Testing

Behaviour is tested in Rust, at the API. The UI is tested against responses the API really gives, so the two cannot drift. A few flows run end to end in each host, enough to show that the parts meet.

## Costs

- Two languages for most features, and a generation step between them.
- TypeScript trusts responses to be what their types say.
- Some precision is lost crossing over, such as a set being unique. Rust checks everything sent to it, so this can mislead the UI but not the core.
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

One change, since two UIs side by side would each need every fix. It starts with one page, home, working in both hosts with its keys and an action. That tries the generated types, both transports, the webview's restrictions, theming and bundling, before much is built on any of them. The rest follows once that has shown which leanings hold.
