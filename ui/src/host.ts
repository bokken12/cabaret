/** What the UI runs in: a browser, or an editor's webview. */

import type { Calls, ChangeId, Identity } from "./api.generated";
import type { CallName, FromWebview, Line, Theme, ToWebview } from "./messages";

export type Host = {
  kind: "browser" | "editor";
  /** What of signing whoever is looking can do, where they do at all. */
  readonly signing?: "in" | "out";
  /** The URL of the page to start on. */
  start(): URL;
  /** Whom calls are answered as, when that is not whoever makes them: nothing can then be changed. */
  readonly viewing: Identity | null;
  viewAs(who: Identity | null): void;
  call<Name extends CallName>(name: Name, request: Calls[Name]["request"]): Promise<Calls[Name]["response"]>;
  /** Say what to call the page shown, the home page having no name of its own. */
  title(title: string | undefined): void;
  /** Hear of the host leading elsewhere, to the page at a URL. */
  onGo(go: (to: URL) => void): () => void;
  /** Hear at once of anything the core is asked about having perhaps changed, where the host can tell. */
  onMoved?(moved: () => void): void;
  /** Whether the host has a newer UI than this, which reloading gets. */
  outdated?: {
    now(): boolean;
    /** Hear of it becoming so. */
    subscribe(changed: () => void): () => void;
  };
  /** Hear how the host highlights code, where it does, now and whenever that changes. */
  onTheme?(told: (theme: Theme | null) => void): void;
  /** Go to workspaces, where the host is on the device that has them. */
  workspaces?: {
    /** Go to a line of the code of a change that is checked out. */
    line(line: Line): void;
    /** Open the one a change is checked out in, on that change. */
    open(change: ChangeId): void;
    /** Whether the one open here has edits yet to be saved. */
    unsaved(): Promise<boolean>;
    /** Close the one open here, it being gone. */
    leave(): void;
  };
};

/** Where a tab keeps whom it is viewed as, for when it is reloaded. */
const VIEWING = "viewing";

/** A browser, whose server answers calls over HTTP. */
function browser(): Host {
  const root = () => document.getElementById("root")!;
  let outdated = false;
  const outdating = new Set<() => void>();
  return {
    kind: "browser",
    get signing() {
      return root().dataset.signing as Host["signing"];
    },
    start: () => new URL(location.href),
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
      const body = JSON.stringify(request);
      const response = await fetch(`/api/${name}`, { method: "POST", headers, body }).catch(() => {
        throw new Error("The server cannot be reached.");
      });
      const build = response.headers.get("Cabaret-Build");
      if (!outdated && build !== null && build !== root().dataset.build) {
        outdated = true;
        outdating.forEach((changed) => changed());
      }
      if (response.status === 401) {
        throw new Error("You are signed out. Reload to sign in again.");
      }
      if (!response.ok) {
        throw new Error(await response.text());
      }
      return response.json();
    },
    title(title) {
      document.title = title === undefined ? "Cabaret" : `${title} · Cabaret`;
    },
    onGo(go) {
      const back = () => go(new URL(location.href));
      addEventListener("popstate", back);
      return () => removeEventListener("popstate", back);
    },
    outdated: {
      now: () => outdated,
      subscribe(changed) {
        outdating.add(changed);
        return () => outdating.delete(changed);
      },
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
  let onGo: ((to: URL) => void) | undefined;
  // There being no URL to have paths of.
  const at = (path: string) => new URL(path, "http://editor");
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
      case "go":
        onGo?.(at(data.path));
        break;
      case "theme":
        // Unless it has changed since.
        if (data.id === document.body.dataset.vscodeThemeId) {
          onTheme(data.theme);
        }
        break;
    }
  });
  const asked = async (message: (id: number) => FromWebview) => {
    const id = calls++;
    const answer = Promise.withResolvers<string>();
    waiting.set(id, answer);
    api.postMessage(message(id));
    return JSON.parse(await answer.promise);
  };
  return {
    kind: "editor",
    start: () => at(document.getElementById("root")!.dataset.start!),
    get viewing() {
      return viewing;
    },
    viewAs(who) {
      viewing = who;
    },
    call: (name, request) =>
      asked((id) => ({ kind: "call", id, name, body: JSON.stringify(request), viewer: viewing })),
    title: (title) => api.postMessage({ kind: "title", title: title ?? "Cabaret" }),
    onGo(go) {
      onGo = go;
      return () => (onGo = undefined);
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
      open: (change) => api.postMessage({ kind: "change", change }),
      unsaved: () => asked((id) => ({ kind: "unsaved", id })),
      leave: () => api.postMessage({ kind: "leave" }),
    },
  };
}

export const host: Host = globalThis.acquireVsCodeApi === undefined ? browser() : webview(acquireVsCodeApi!());
