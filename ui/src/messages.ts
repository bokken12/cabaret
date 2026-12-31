/** What passes between the UI in a webview and the extension around it. */

import type { Calls, ChangeId, RepoPath } from "./api.generated.js";

export type CallName = keyof Calls;

/** A line, counted from one, of a file of a change's. */
export type Line = { change: ChangeId; path: RepoPath; line: number };

/** How code is highlighted, as a TextMate theme. */
export type Theme = {
  type: "light" | "dark";
  colors: Record<string, string>;
  tokenColors: { name?: string; scope?: string | string[]; settings: { foreground?: string; fontStyle?: string } }[];
};

/** What the UI in a webview says to the extension. */
export type FromWebview =
  | { kind: "call"; id: number; name: CallName; body: string }
  | ({ kind: "line" } & Line)
  /** To open the workspace a change is checked out in, on that change. */
  | { kind: "open"; change: ChangeId }
  /** To close the workspace open here, it being gone. */
  | { kind: "leave" }
  /** Asks how the theme in use highlights code. */
  | { kind: "theme"; id: string };

/** What the extension says to it. */
export type ToWebview =
  | { kind: "answer"; id: number; json: string }
  | { kind: "failure"; id: number; why: string }
  | { kind: "moved" }
  /** `null` where that cannot be read. */
  | { kind: "theme"; id: string; theme: Theme | null };
