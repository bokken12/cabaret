/** What passes between the UI in a webview and the extension around it. */

import type { Calls, ChangeId, RepoPath } from "./api.generated.js";

export type CallName = keyof Calls;

/** A line, counted from one, of a file of a change's. */
export type Line = { change: ChangeId; path: RepoPath; line: number };

/** What the UI in a webview says to the extension. */
export type FromWebview = { kind: "call"; id: number; name: CallName; body: string } | ({ kind: "line" } & Line);

/** What the extension says to it. */
export type ToWebview =
  | { kind: "answer"; id: number; json: string }
  | { kind: "failure"; id: number; why: string }
  | { kind: "moved" };
