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

Git is what it is bad at. Reading a large repository fast needs `gix`, as `stack.md` says, and the review rules belong with what reads it, where the CLI shares them. The CLI is mainly for agents, and gives facts plainly rather than pages.

So the line goes between deciding and presenting.

## The Line

**Rust decides.** What a change's next step is, who owes review, whose move it is and how much waits on it, which files and hunks a view diffs, which actions a viewer may take now, what safeguards refuse.

**TypeScript presents.** What pages there are and what is on them, order, nesting, layout, wording, keys, dialogs, URLs, cursor, selection, folds, highlighting.

Two tests for where something goes:

- If it follows from the review rules, or takes reading the repository, it is Rust's.
- If it could be done differently without anyone being wrong about the state of a change, it is TypeScript's.

Home shows where this falls. Rust gives the changes that matter to a viewer, and for each the facts: its parents, its next step and whether that is the viewer's to take, the files they have left to review, the `CR`s asking them, how much waits on them. That there is a home, that it has an inbox and an outbox, and how each is ordered and drawn, is the UI's. Rust has no notion of it.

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

- **The browser** uses HTTP, from the Rust server, which also serves the UI's built files. A release of the server has them built into it, so there is one file to deploy; Node builds them but does not run in the deployment.
- **VS Code** uses NAPI, through the extension host. A local server would unify the transports, but needs starting, stopping, a port, authentication and version matching, for the reasons `vscode.md` chose NAPI. If NAPI proves the more awkward, this can be revisited without the UI noticing.

`cab` may later serve the same UI locally.

## The UI

One package that both hosts load, in React. Behaviour is shared by default: a page, key or action exists in both hosts unless one cannot support it.

The UI draws its own dialogs, pickers, prompts and menus, right-click menus included, rather than using VS Code's. Each is then written once and the same in both hosts, and can show more than a native one has room for. Using VS Code's own widgets is worth little beside that.

Leanings:

- Data from the core is a cache, refetched after an action or once something moved, rather than edited in place.
- What pages show says the `Version` it was read at: a hash of the refs of a change and its parents, or of every change. A page in view asks for the latest one, and fetches again when it differs. A change's page asks often, since in a busy repository little of what moves is its own; home asks less often, since there something always has. Asking is cheap and needs no record of who is watching, where a connection held open for each tab would save only the asking.
- A diff being read stays as it was until its reader asks for the latest.
- URLs are whatever suits the UI and reads well when shared. None need outlive the old ones.
- Page keys are handled by the UI in both hosts, from one list.
- Colors are CSS variables, which VS Code's own fill in the webview.

### Design

The UI is designed afresh, from what someone reviewing or shepherding changes needs to see and do. The pages written in Rust are a reference for what there is to show and do, not for how: their layout owes much to what was easy to write as HTML in strings. Where buttons go, what is a menu, what is a page of its own and what opens in place are all open.

It should feel at home in both hosts: like a well-made app in a browser, and in VS Code like part of the editor, taking its colors, fonts and density.

What is kept, having been thought through:

- **An inbox and an outbox.** What waits on you, and what you wait on.
- **Home as a graph.** Each change is one row, set in by its depth in the stack, with lines drawn to every one of its parents. No change is repeated, and no parent is left to a note beside it. Where each change has one parent this reads as a simple tree. Ancestors there only for context are set apart from the changes a section is about. `home.md` has the reasoning.
- **A change's page answers "what now?" first.** Its next step comes with why and one button to take it, then its life as stages (draft, owners, everyone, land), each a way to put it there. Review shows how far each person is, those waited on standing out. Sections with nothing in them are left out, so that what there is stays findable. Everything is edited where it is shown.
- **Keys for everything, and everything without keys.** As `keybindings.md` has it.

### Diffs

Rust says what a view diffs, down to the hunks, so that line counts and every frontend agree. The UI draws them with `@pierre/diffs`, behind a component of our own since its API is still moving. It draws only the lines in view, which keeps a diff of tens of thousands of lines smooth, and loads only once a diff is opened, with each language on its own.

One file is shown at a time, across the whole window, with the rest of its view a key away. That keeps marking a file and moving to the next one motion. Several can be selected to be read, and marked, together. Changing tabs keeps to the same files, so that one can be compared as a whole and as what is left to review.

The same page is VS Code's diff too, rather than its native one, so that both hosts look and work alike. What that gives up is editing in place and go-to-definition. In their stead a diff has a cursor, and Enter goes to its line in the file itself, in the change's workspace, offering to check the change out or create a workspace if it has none. Code is highlighted as the editor's theme does, which the extension reads from the theme's own file.

## The Hosts

**The extension** becomes a host for the UI, along with what VS Code alone can do: opening a file to edit, `CR` highlights, and palette commands. Where a command and a page do the same thing, it is written once, in the UI: a command that has something to ask brings up the UI to ask it.

**The server** keeps its auth, sync scheduling and exports. Pages it writes itself move to the UI. A tab in view asks every few seconds whether what it shows is still as it was, and says so when its UI is older than the server's.

## What Goes

HTML written in Rust, and what exists to work around it: forms as the encoding of actions, notices in cookies, pages fetched to find a button in, and rendering that branches on its host. Much of the NAPI surface should go with it.

`cabaret-page` stays only for what `cab` prints: a change and its files, as text.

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

One change, since two UIs side by side would each need every fix. It starts with one page, home, designed and working in both hosts with its graph, its keys and an action. That tries the generated types, both transports, the webview's restrictions, theming and bundling, before much is built on any of them. The rest follows once that has shown which leanings hold.
