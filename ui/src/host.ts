/** What the UI runs in: a browser, or an editor's webview. */

import type { Calls, ChangeId, Identity } from "./api.generated";
import type { CallName, FromWebview, Line, Theme, ToWebview } from "./messages";

export type Host = {
  kind: "browser" | "editor";
  /** What of signing whoever is looking can do, where they do at all. */
  readonly signing?: "in" | "out";
  /** The URL of the page to start on. */
  start(): string;
  /** Whom calls are answered as, when that is not whoever makes them: nothing can then be changed. */
  readonly viewing: Identity | null;
  viewAs(who: Identity | null): void;
  call<Name extends CallName>(name: Name, request: Calls[Name]["request"]): Promise<Calls[Name]["response"]>;
  /** Hear of anything the core is asked about having perhaps changed. */
  onMoved(moved: () => void): void;
  /** Hear how the host highlights code, where it does, now and whenever that changes. */
  onTheme?(told: (theme: Theme | null) => void): void;
  /** Go to workspaces, where the host is on the device that has them. */
  workspaces?: {
    /** Go to a line of the code of a change that is checked out. */
    line(line: Line): void;
    /** Open the one a change is checked out in, on that change. */
    open(change: ChangeId): void;
    /** Close the one open here, it being gone. */
    leave(): void;
  };
};

/** Where a tab keeps whom it is viewed as, for when it is reloaded. */
const VIEWING = "viewing";

/** A browser, whose server answers calls over HTTP. */
function browser(): Host {
  return {
    kind: "browser",
    get signing() {
      return document.getElementById("root")!.dataset.signing as Host["signing"];
    },
    start: () => location.href,
    get viewing() {
      return sessionStorage.getItem(VIEWING) as Identity | null;
    },
    viewAs(who) {
      if (who === null) {
        sessionStorage.removeItem(VIEWING);
      } else {
        sessionStorage.setItem(VIEWING, who);
      }
    },
    async call(name, request) {
      // Encoded, as a header holds little but ASCII.
      const headers = this.viewing === null ? undefined : { "Cabaret-Viewer": encodeURIComponent(this.viewing) };
      const response = await fetch(`/api/${name}`, { method: "POST", headers, body: JSON.stringify(request) });
      if (response.status === 401) {
        throw new Error("You are signed out. Reload to sign in again.");
      }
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
  let viewing: Identity | null = null;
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
    start: () => new URL(document.getElementById("root")!.dataset.start!, "http://editor").href,
    get viewing() {
      return viewing;
    },
    viewAs(who) {
      viewing = who;
    },
    async call(name, request) {
      const id = calls++;
      const answer = Promise.withResolvers<string>();
      waiting.set(id, answer);
      api.postMessage({ kind: "call", id, name, body: JSON.stringify(request), viewer: viewing });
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
    workspaces: {
      line: (line) => api.postMessage({ kind: "line", ...line }),
      open: (change) => api.postMessage({ kind: "open", change }),
      leave: () => api.postMessage({ kind: "leave" }),
    },
  };
}

export const host: Host = globalThis.acquireVsCodeApi === undefined ? browser() : webview(acquireVsCodeApi!());
