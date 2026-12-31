/** What the UI runs in: a browser, or an editor's webview. */

import type { Calls } from "./api.generated";
import type { CallName, FromWebview, Line, Theme, ToWebview } from "./messages";

export type Host = {
  kind: "browser" | "editor";
  call<Name extends CallName>(name: Name, request: Calls[Name]["request"]): Promise<Calls[Name]["response"]>;
  /** Hear of anything the core is asked about having perhaps changed. */
  onMoved(moved: () => void): void;
  /** Hear how the host highlights code, where it does, now and whenever that changes. */
  onTheme?(told: (theme: Theme | null) => void): void;
  /** Go to a line of the code, where the host has code to go to. */
  line?(line: Line): void;
};

/** A browser, whose server answers calls over HTTP. */
function browser(): Host {
  return {
    kind: "browser",
    async call(name, request) {
      const response = await fetch(`/api/${name}`, { method: "POST", body: JSON.stringify(request) });
      if (!response.ok) {
        throw new Error(await response.text());
      }
      return response.json();
    },
    onMoved(moved) {
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "visible") {
          moved();
        }
      });
    },
  };
}

type WebviewApi = { postMessage(message: FromWebview): void };

declare global {
  var acquireVsCodeApi: (() => WebviewApi) | undefined;
}

function webview(api: WebviewApi): Host {
  const waiting = new Map<number, PromiseWithResolvers<string>>();
  let calls = 0;
  let onMoved = () => {};
  let onTheme: (theme: Theme | null) => void = () => {};
  addEventListener("message", ({ data }: MessageEvent<ToWebview>) => {
    switch (data.kind) {
      case "answer":
        waiting.get(data.id)?.resolve(data.json);
        waiting.delete(data.id);
        break;
      case "failure":
        waiting.get(data.id)?.reject(new Error(data.why));
        waiting.delete(data.id);
        break;
      case "moved":
        onMoved();
        break;
      case "theme":
        // Unless it has changed since.
        if (data.id === document.body.dataset.vscodeThemeId) {
          onTheme(data.theme);
        }
        break;
    }
  });
  return {
    kind: "editor",
    async call(name, request) {
      const id = calls++;
      const answer = Promise.withResolvers<string>();
      waiting.set(id, answer);
      api.postMessage({ kind: "call", id, name, body: JSON.stringify(request) });
      return JSON.parse(await answer.promise);
    },
    onMoved(moved) {
      onMoved = moved;
    },
    onTheme(told) {
      onTheme = told;
      const ask = () => api.postMessage({ kind: "theme", id: document.body.dataset.vscodeThemeId! });
      new MutationObserver(ask).observe(document.body, { attributeFilter: ["data-vscode-theme-id"] });
      ask();
    },
    line(line) {
      api.postMessage({ kind: "line", ...line });
    },
  };
}

export const host: Host = globalThis.acquireVsCodeApi === undefined ? browser() : webview(acquireVsCodeApi!());
