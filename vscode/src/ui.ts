import { randomBytes } from "node:crypto";

import type { ChangeId } from "@cabaret/node";
import type { FromWebview, Line, ToWebview } from "@cabaret/ui/messages";
import * as vscode from "vscode";

import { errorMessage, reporting, openCabaret } from "./session.js";
import { readTheme } from "./theme.js";

/** The web UI in a panel, its calls answered from this window's repository. */
export class Ui implements vscode.Disposable {
  private panel: vscode.WebviewPanel | undefined;

  /** `rendering` is told of each time the UI is about to be shown. */
  constructor(
    private readonly extension: vscode.Uri,
    private readonly rendering: () => void,
    private readonly workspaces: {
      line(line: Line): Promise<void>;
      open(change: ChangeId): Promise<void>;
      leave(): Promise<void>;
    },
  ) {}

  /** Show it, on `change` where it is not already up. */
  show(change?: ChangeId): void {
    this.rendering();
    if (this.panel === undefined) {
      this.panel = this.create(change === undefined ? "/" : `/changes/${encodeURIComponent(change)}`);
    }
    this.panel.reveal();
  }

  /** Have it ask again for what it shows, as the repository may have changed. */
  moved(): void {
    this.post({ kind: "moved" });
  }

  dispose(): void {
    this.panel?.dispose();
  }

  private post(message: ToWebview): void {
    void this.panel?.webview.postMessage(message);
  }

  private create(start: string): vscode.WebviewPanel {
    const files = vscode.Uri.joinPath(this.extension, "out", "ui");
    const panel = vscode.window.createWebviewPanel("cabaret.ui", "Cabaret", vscode.ViewColumn.Active, {
      enableScripts: true,
      localResourceRoots: [files],
      retainContextWhenHidden: true,
    });
    const { webview } = panel;
    const file = (name: string) => webview.asWebviewUri(vscode.Uri.joinPath(files, name)).toString();
    const nonce = randomBytes(16).toString("base64");
    webview.onDidReceiveMessage((message: FromWebview) => reporting(() => this.receive(message)));
    panel.onDidDispose(() => {
      this.panel = undefined;
    });
    // Highlighted code is styled inline, and scripts loaded by others have no nonce.
    webview.html = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy"
  content="default-src 'none'; style-src ${webview.cspSource} 'unsafe-inline'; script-src 'nonce-${nonce}' ${webview.cspSource}">
<link rel="stylesheet" href="${file("ui.css")}">
</head>
<body>
<div id="root" data-start="${start}"></div>
<script nonce="${nonce}" type="module" src="${file("ui.js")}"></script>
</body>
</html>`;
    return panel;
  }

  private async receive(message: FromWebview): Promise<void> {
    switch (message.kind) {
      case "line":
        return this.workspaces.line(message);
      case "open":
        return this.workspaces.open(message.change);
      case "leave":
        return this.workspaces.leave();
      case "theme":
        this.post({ kind: "theme", id: message.id, theme: (await readTheme(message.id)) ?? null });
        return;
      case "call":
        await this.answer(message);
    }
  }

  private async answer({ id, name, body, viewer }: FromWebview & { kind: "call" }): Promise<void> {
    try {
      this.post({ kind: "answer", id, json: await openCabaret().call(name, body, viewer) });
    } catch (error) {
      this.post({ kind: "failure", id, why: errorMessage(error) });
    }
  }
}
