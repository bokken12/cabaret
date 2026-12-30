import { randomBytes } from "node:crypto";

import {
  type ChangedFile,
  type ChangeId,
  type Link,
  PAGE_KEYS,
  PAGE_STYLE,
  pageLink,
  parseLink,
  type Route,
} from "@cabaret/node";
import * as vscode from "vscode";

import { openFileDiffs, replacingActive } from "./fileDiffs.js";
import { type Destination, followLine, HOME, openFile, pageKind } from "./routes.js";
import { despite, viewedCabaret, reporting } from "./session.js";

const VIEW_TYPE = "cabaret.page";

/** What the page's script, `media/page.js`, says happened on it. */
type Message =
  | { kind: "ready" }
  /** The cursor is on a row, which leads to `link` if anywhere, and the rows leading to `selected` are selected. */
  | { kind: "cursor"; link?: string; selected: string[] }
  | { kind: "follow"; link: string }
  | { kind: "command"; command: string }
  /** The button called `label` posted `body`. */
  | { kind: "submit"; label: string; body: string };

/** What the page's script keeps for the page to be shown again once the window reloads. */
type State = { link: string };

/** Whether a row leading to `link` stands for `file`, itself or in the folder the row is for. */
function names(link: Link, { path }: ChangedFile): boolean {
  switch (link.kind) {
    case "Diff":
      return link.paths.length === 0 || link.paths.includes(path);
    case "Folder":
      return path.startsWith(`${link.folder}/`);
    case "Page":
    case "Line":
      return false;
  }
}

function linkedPage(link: string): Link & { kind: "Page" } {
  const parsed = parseLink(link);
  if (parsed.kind !== "Page") {
    throw new Error(`${link} is no page, shown as one`);
  }
  return parsed;
}

function isPageTab(tab: vscode.Tab | undefined): boolean {
  // The editor prefixes the view type.
  return tab?.input instanceof vscode.TabInputWebview && tab.input.viewType.endsWith(VIEW_TYPE);
}

/** The one panel pages are shown in, each in place of the last, and what on it a command is to act on. */
export class Page {
  /** The page last shown, resent if the script starts over. */
  private page: { link: string; html: string } | undefined;
  /** Whether the script is there to hear of pages. */
  private ready = false;
  /** Counts renders, so that one overtaken by a later one is dropped. */
  private renders = 0;
  private cursor: string | undefined;
  private selected: string[] = [];

  constructor(
    readonly panel: vscode.WebviewPanel,
    private link: string,
    private readonly rendering: () => void,
    media: vscode.Uri,
  ) {
    const { webview } = panel;
    webview.options = { enableScripts: true, localResourceRoots: [media] };
    const nonce = randomBytes(16).toString("base64");
    const asset = (name: string) => webview.asWebviewUri(vscode.Uri.joinPath(media, name)).toString();
    webview.onDidReceiveMessage((message: Message) => reporting(() => this.receive(message)));
    webview.html = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy"
  content="default-src 'none'; style-src ${webview.cspSource} 'nonce-${nonce}'; script-src ${webview.cspSource} 'nonce-${nonce}'">
<style nonce="${nonce}">${PAGE_STYLE}</style>
<link rel="stylesheet" href="${asset("page.css")}">
</head>
<body>
<main></main>
<script nonce="${nonce}">${PAGE_KEYS}</script>
<script src="${asset("page.js")}"></script>
</body>
</html>`;
  }

  get route(): Route {
    return linkedPage(this.link).route;
  }

  /** Show what `link` leads to: a page here, or diffs in the editor's own diff view. */
  async go(link: string): Promise<void> {
    const parsed = parseLink(link);
    if (parsed.kind === "Diff" || parsed.kind === "Folder") {
      const cabaret = viewedCabaret();
      const files = await cabaret.viewFiles(parsed.change, parsed.view, parsed.land);
      const named = files.filter((file) => names(parsed, file));
      await openFileDiffs(cabaret, parsed.view, parsed, named);
      return;
    }
    if (parsed.kind === "Line") {
      await followLine(parsed);
      return;
    }
    this.link = link;
    this.cursor = undefined;
    this.selected = [];
    await this.render(false);
  }

  /** `refreshing` leaves alone a page that is being typed in. */
  async render(refreshing: boolean): Promise<void> {
    const render = ++this.renders;
    const { link } = this;
    this.rendering();
    const { title, html } = await viewedCabaret().htmlPage(link);
    if (render !== this.renders) {
      return;
    }
    this.panel.title = title;
    this.page = { link, html };
    if (this.ready) {
      await this.panel.webview.postMessage({ ...this.page, refreshing });
    }
  }

  private async receive(message: Message): Promise<void> {
    switch (message.kind) {
      case "ready":
        this.ready = true;
        if (this.page !== undefined) {
          await this.panel.webview.postMessage(this.page);
        }
        break;
      case "cursor":
        this.cursor = message.link;
        this.selected = message.selected;
        break;
      case "follow":
        await this.go(message.link);
        break;
      case "command":
        await vscode.commands.executeCommand(message.command);
        break;
      case "submit":
        await this.submit(message.label, message.body);
        break;
    }
  }

  private async submit(label: string, body: string): Promise<void> {
    const acted = await despite(label, "Proceed Anyway", (allow) => viewedCabaret().act(body, allow));
    if (acted !== undefined) {
      vscode.window.showInformationMessage(`Cabaret: ${acted.done.report}`);
      await this.go(acted.done.back);
    }
  }

  /** Whether rows are selected, rather than the cursor only resting on one. */
  get selecting(): boolean {
    return this.selected.length > 0;
  }

  /** The change it is about: on the home page the one under the cursor. */
  change(): ChangeId | undefined {
    const { route } = this;
    if (route.kind !== "Home") {
      return route.change;
    }
    const link = this.cursor === undefined ? undefined : parseLink(this.cursor);
    return link?.kind === "Page" && link.route.kind === "Show" ? link.route.change : undefined;
  }

  /** The changes selected on the home page, top down, refusing none; undefined where nothing is selected. */
  selectedChanges(): ChangeId[] | undefined {
    if (this.route.kind !== "Home" || !this.selecting) {
      return undefined;
    }
    const changes = this.selected.flatMap((link) => {
      const { route } = linkedPage(link);
      if (route.kind !== "Show") {
        throw new Error(`${link} is selected, but is no change`);
      }
      return route.land === undefined ? [route.change] : [];
    });
    if (changes.length === 0) {
      throw new Error("no change is selected, other than as it landed");
    }
    return changes;
  }

  /** The files selected on a view's page, or under the cursor; refuses none. */
  async selectedFiles(): Promise<ChangedFile[]> {
    const { route } = this;
    if (route.kind !== "Files") {
      throw new Error(`the ${pageKind(route)} page lists no files`);
    }
    const rows = this.selecting || this.cursor === undefined ? this.selected : [this.cursor];
    const links = rows.map(parseLink);
    const files = (await viewedCabaret().viewFiles(route.change, route.view, route.land)).filter((file) =>
      links.some((link) => names(link, file)),
    );
    if (files.length === 0) {
      throw new Error("no file is selected");
    }
    return files;
  }

  /** Go where the cursor leads. */
  async follow(): Promise<void> {
    if (this.cursor !== undefined) {
      await this.go(this.cursor);
    }
  }
}

/** Pages as HTML, all in one panel; diffs open beside it, and lead back to it. */
export class Pages implements vscode.WebviewPanelSerializer<State> {
  private shown: Page | undefined;
  private readonly media: vscode.Uri;

  /** `rendering` is told of each page about to be. */
  constructor(
    extension: vscode.Uri,
    private readonly rendering: () => void,
  ) {
    this.media = vscode.Uri.joinPath(extension, "media");
  }

  register(): vscode.Disposable {
    return vscode.window.registerWebviewPanelSerializer(VIEW_TYPE, this);
  }

  private create(): vscode.WebviewPanel {
    const options = { enableFindWidget: true, retainContextWhenHidden: true };
    return vscode.window.createWebviewPanel(VIEW_TYPE, "Cabaret", vscode.ViewColumn.Active, options);
  }

  private adopt(panel: vscode.WebviewPanel, link: string): Page {
    const page = new Page(panel, link, this.rendering, this.media);
    this.shown = page;
    panel.onDidDispose(() => {
      if (this.shown === page) {
        this.shown = undefined;
      }
    });
    let visible = panel.visible;
    panel.onDidChangeViewState(() => {
      // It may have missed a change nothing reports, such as an edit to another workspace's files.
      if (panel.visible && !visible) {
        void reporting(() => page.render(true));
      }
      visible = panel.visible;
    });
    return page;
  }

  /** A panel kept open through the window reloading. */
  async deserializeWebviewPanel(panel: vscode.WebviewPanel, state: State | undefined): Promise<void> {
    if (this.shown !== undefined) {
      panel.dispose();
      return;
    }
    await this.adopt(panel, state?.link ?? pageLink(HOME)).render(false);
  }

  /** The page the user is on. */
  active(): Page | undefined {
    return this.shown?.panel.active ? this.shown : undefined;
  }

  /** Render `route` from the repository and show it. */
  async open(route: Route): Promise<void> {
    const link = pageLink(route);
    await replacingActive(async () => {
      const page = this.shown ?? this.adopt(this.create(), link);
      await page.go(link);
      page.panel.reveal();
      await this.arrival();
    });
  }

  /** Once the panel's is the active tab, titled for its page, which the editor makes it in its own time. */
  private async arrival(): Promise<void> {
    const arrived = () => {
      const tab = vscode.window.tabGroups.activeTabGroup.activeTab;
      return this.shown === undefined || (isPageTab(tab) && tab?.label === this.shown.panel.title);
    };
    if (arrived()) {
      return;
    }
    await new Promise<void>((resolve) => {
      const check = () => {
        if (arrived()) {
          listeners.dispose();
          resolve();
        }
      };
      const { tabGroups } = vscode.window;
      const listeners = vscode.Disposable.from(tabGroups.onDidChangeTabs(check), tabGroups.onDidChangeTabGroups(check));
    });
  }

  /** Render the page again if in view, as the repository may have changed underneath it. */
  async refreshOpen(): Promise<void> {
    if (this.shown?.panel.visible) {
      await this.shown.render(true);
    }
  }
}

export async function show(pages: Pages, destination: Destination): Promise<void> {
  await (destination.kind === "file" ? openFile(destination) : pages.open(destination));
}
