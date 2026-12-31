/** What the UI runs in: a browser, or an editor's webview. */

import type { Calls } from "./api.generated";
import type { CallName, Diffing, FromWebview, Line, ToWebview } from "./messages";

export type Host = {
  kind: "browser" | "editor";
  call<Name extends CallName>(name: Name, request: Calls[Name]["request"]): Promise<Calls[Name]["response"]>;
  /** Hear of anything the core is asked about having perhaps changed. */
  onMoved(moved: () => void): void;
  /** Show how `files` differ. */
  diff(diffing: Diffing): void;
  /** Go to a line of the code. */
  line(line: Line): void;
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
    diff({ change, land, view, files }) {
      const query = new URLSearchParams({ change, view });
      if (land !== null) {
        query.set("land", land);
      }
      for (const file of files) {
        // Both ends of a rename, which is only seen as one with its source in view.
        if ("from" in file) {
          query.append("path", file.from);
        }
        query.append("path", file.path);
      }
      location.assign(`/diff?${query}`);
    },
    line({ change, path, line }) {
      location.assign(`/line?${new URLSearchParams({ change, path, line: String(line) })}`);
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
    diff(diffing) {
      api.postMessage({ kind: "diff", ...diffing });
    },
    line(line) {
      api.postMessage({ kind: "line", ...line });
    },
  };
}

export const host: Host = globalThis.acquireVsCodeApi === undefined ? browser() : webview(acquireVsCodeApi!());
