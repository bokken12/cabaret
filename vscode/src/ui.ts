import { randomBytes } from "node:crypto";

import type { ChangeId, DiffView, FromWebview, ToWebview } from "@cabaret/ui/messages";
import * as vscode from "vscode";

import { errorMessage, reporting, openCabaret } from "./session.js";
import { readTheme } from "./theme.js";
import type { Destination } from "./workspaces.js";

/** The UI's page of everything that concerns the viewer. */
export const HOME = "/";

/** The UI's page of `change`, or of what `tab` has of it. */
export const changePage = (change: ChangeId, tab?: DiffView): string =>
  `/changes/${encodeURIComponent(change)}${tab === undefined ? "" : `/${tab}`}`;

/** The web UI in a panel, its calls answered from this window's repository. */
export class Ui implements vscode.Disposable {
  private panel: vscode.WebviewPanel | undefined;

  constructor(
    private readonly extension: vscode.Uri,
    private readonly around: {
      /** Hears of each time it is about to be shown. */
      onShow(): void;
      goTo(destination: Destination): Promise<void>;
    },
  ) {}

  /** Show the page at `path`. */
  show(path: string): void {
    this.around.onShow();
    if (this.panel === undefined) {
      this.panel = this.create(path);
    } else {
      this.post({ kind: "go", path });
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
      case "change":
        return this.around.goTo(message);
      case "leave":
        await vscode.commands.executeCommand("workbench.action.closeFolder");
        return;
      case "unsaved": {
        const { textDocuments, notebookDocuments, getWorkspaceFolder } = vscode.workspace;
        const open = [...textDocuments, ...notebookDocuments];
        const unsaved = open.some(({ isDirty, uri }) => isDirty && getWorkspaceFolder(uri) !== undefined);
        this.post({ kind: "answer", id: message.id, json: JSON.stringify(unsaved) });
        return;
      }
      case "title":
        this.panel!.title = message.title;
        return;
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
