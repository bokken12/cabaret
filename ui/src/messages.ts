/** What passes between the UI in a webview and the extension around it. */

import type { Calls, ChangedFile, ChangeId, DiffView, RepoPath, RevisionId } from "./api.generated.js";

export type CallName = keyof Calls;

/** Files as a view of a change diffs them. */
export type Diffing = { change: ChangeId; land: RevisionId | null; view: DiffView; files: ChangedFile[] };

/** A line, counted from one, of a file of a change's. */
export type Line = { change: ChangeId; path: RepoPath; line: number };

/** What the UI in a webview says to the extension. */
export type FromWebview =
  | { kind: "call"; id: number; name: CallName; body: string }
  | ({ kind: "diff" } & Diffing)
  | ({ kind: "line" } & Line);

/** What the extension says to it. */
export type ToWebview =
  | { kind: "answer"; id: number; json: string }
  | { kind: "failure"; id: number; why: string }
  | { kind: "moved" };
