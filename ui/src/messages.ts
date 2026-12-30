/** What passes between the UI in a webview and the extension around it. */

import type { Calls, ChangeId } from "./api.generated.js";

export type CallName = keyof Calls;

/** What the UI in a webview says to the extension. */
export type FromWebview =
  | { kind: "call"; id: number; name: CallName; body: string }
  | { kind: "open"; change: ChangeId };

/** What the extension says to it. */
export type ToWebview =
  | { kind: "answer"; id: number; json: string }
  | { kind: "failure"; id: number; why: string }
  | { kind: "moved" };
