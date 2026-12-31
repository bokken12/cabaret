Cabaret's pages move from HTML written by Rust to one TypeScript UI, shared by the browser and VS Code, over a typed API. Rust decides what is so of a change; TypeScript decides how to show it. docs/agent/architecture.md has the reasoning.

Where to start:
- crates/api: the calls the UI makes. Their TypeScript types are generated into ui/src/api.generated.ts.
- crates/lib/src/concerns.rs and detail.rs: the facts that home and a change's page show.
- crates/lib/src/version.rs and ui/src/live.ts: how open pages stay up to date.
- ui/src: home/, change/, and shell.tsx, which has the dialogs, menus and keys.
- vscode/src: what is left of the extension, hosting the UI and marking CRs in files.
- crates/server: serves the UI and the calls, now over axum. Release builds contain the UI, so they need Node and pnpm, and --ui is gone.

Gone are the Rust HTML pages (crates/html) and the extension's own views and native diffs.

Still to do: docs/frontends.md, vscode.md, stack.md and keybindings.md describe the old UI, and the deployment's playbook needs Node and pnpm where it builds the server. Descriptions show as plain text for now.