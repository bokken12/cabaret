import {
  type Cabaret,
  type ChangedFile,
  type ChangeId,
  type Segment,
  type Tag,
  type Target,
  type Text,
  type Route,
} from "@cabaret/node";
import * as vscode from "vscode";

import { editDescription, editTitle } from "./descriptions.js";
import { openFileDiffs, replacingActive } from "./fileDiffs.js";
import { type ActivePage, type Pages } from "./pages.js";
import { followLine, openPageUri, pageKind, parseRoute, routeUri, SCHEME, targetRoute } from "./routes.js";
import { errorMessage, viewedCabaret } from "./session.js";

// CR-someday: delete text pages from the editor, which shows HTML ones unless told otherwise.

// TODO-someday(joel): ensure unicode glyph appearance is okay on linux and windows.

/** The language of pages, whose `configurationDefaults` close line gaps in their box drawing. */
const PAGE_LANGUAGE = "cabaret";

function pageText(page: Text): string {
  return page.lines.map((line) => `${line.segments.map((segment) => segment.text).join("")}\n`).join("");
}

/** Every segment with its range in the rendered text. */
function* placed(page: Text): Generator<{ segment: Segment; range: vscode.Range }> {
  for (const [line, { segments }] of page.lines.entries()) {
    let start = 0;
    for (const segment of segments) {
      const end = start + segment.text.length;
      yield { segment, range: new vscode.Range(line, start, line, end) };
      start = end;
    }
  }
}

/** A targeted segment under the cursor, else the line's own target. */
function targetAt(page: Text, position: vscode.Position): Target | undefined {
  const line = page.lines[position.line];
  if (line === undefined) {
    return undefined;
  }
  let start = 0;
  for (const segment of line.segments) {
    const end = start + segment.text.length;
    if (segment.target !== undefined && position.character >= start && position.character < end) {
      return segment.target;
    }
    start = end;
  }
  return line.target;
}

const themed = (color: string): vscode.DecorationRenderOptions => ({ color: new vscode.ThemeColor(color) });

const STYLES: Record<Tag, vscode.DecorationRenderOptions> = {
  Archived: themed("disabledForeground"),
  Blocked: themed("errorForeground"),
  Heading: { fontWeight: "bold" },
  ChangeId: themed("textLink.foreground"),
  Revision: themed("textPreformat.foreground"),
  Label: themed("descriptionForeground"),
  Accent: themed("cabaret.accentForeground"),
  Shortcut: {
    ...themed("keybindingLabel.foreground"),
    backgroundColor: new vscode.ThemeColor("keybindingLabel.background"),
    border: "1px solid",
    borderColor: new vscode.ThemeColor("keybindingLabel.border"),
    borderRadius: "3px",
    fontWeight: "bold",
  },
  Muted: themed("descriptionForeground"),
  Added: themed("gitDecoration.addedResourceForeground"),
  Deleted: themed("gitDecoration.deletedResourceForeground"),
  Modified: themed("gitDecoration.modifiedResourceForeground"),
  Renamed: themed("gitDecoration.renamedResourceForeground"),
  Copied: themed("gitDecoration.addedResourceForeground"),
};

const TAGS = Object.keys(STYLES) as Tag[];

/** `document`, in the page language if it is a page. */
export async function inPageLanguage(document: vscode.TextDocument): Promise<vscode.TextDocument> {
  return document.uri.scheme !== SCHEME || document.languageId === PAGE_LANGUAGE
    ? document
    : vscode.languages.setTextDocumentLanguage(document, PAGE_LANGUAGE);
}

function openDocument(uri: vscode.Uri): vscode.TextDocument | undefined {
  return vscode.workspace.textDocuments.find((document) => document.uri.toString() === uri.toString());
}

/**
 * Serves `cabaret:` pages and paints their tags onto whichever editors show them.
 *
 * A page shows repository state that anything, in this window or not, may change at any time, so
 * rather than track which pages an action affects, every open page is re-rendered whenever the
 * state may have changed, and each page again as it comes into view.
 */
export class TextPages
  implements
    Pages,
    vscode.TextDocumentContentProvider,
    vscode.DocumentLinkProvider,
    vscode.FoldingRangeProvider,
    vscode.Disposable
{
  private readonly served = new Map<string, Text>();
  /** What to serve on the re-read that `changed` triggers. */
  private readonly pending = new Map<string, Text>();
  /** Each page's latest update, so that updates are served in the order they were started. */
  private readonly updates = new Map<string, Promise<void>>();
  /** The pages on screen, to tell those coming into view. */
  private onScreen = new Set<string>();
  /**
   * Where the cursor last was on each page, to put it back on reopening: VS Code reopens a closed
   * page at the top, and Vim keeps its own cursor where it was, so the two disagree otherwise. A
   * page never visited starts at its own cursor.
   */
  private readonly selections = new Map<string, vscode.Selection>();
  private readonly changed = new vscode.EventEmitter<vscode.Uri>();
  private readonly decorations = Object.fromEntries(
    TAGS.map((tag) => [tag, vscode.window.createTextEditorDecorationType(STYLES[tag])]),
  ) as Record<Tag, vscode.TextEditorDecorationType>;
  readonly onDidChange = this.changed.event;

  /** `rendering` is told of each page about to be. */
  constructor(private readonly rendering: () => void) {}

  dispose(): void {
    this.changed.dispose();
    for (const decoration of Object.values(this.decorations)) {
      decoration.dispose();
    }
    this.served.clear();
    this.pending.clear();
    this.selections.clear();
  }

  async provideTextDocumentContent(uri: vscode.Uri): Promise<string> {
    const key = uri.toString();
    const pending = this.pending.get(key);
    if (pending !== undefined) {
      this.pending.delete(key);
      this.served.set(key, pending);
      return pageText(pending);
    }
    const page = await this.render(uri);
    this.served.set(key, page);
    return pageText(page);
  }

  /** The page `uri` now shows in the repository. */
  private async render(uri: vscode.Uri): Promise<Text> {
    const route = parseRoute(uri);
    this.rendering();
    return viewedCabaret().page(route);
  }

  /** `run` an update of the page at `uri` once its earlier updates are done. */
  private update(uri: vscode.Uri, run: () => Promise<void>): Promise<void> {
    const key = uri.toString();
    const updated = (this.updates.get(key) ?? Promise.resolve()).then(run, run);
    this.updates.set(key, updated);
    return updated;
  }

  /**
   * Show `next` in the open document of `uri`, rather than leave it stale until the re-read that
   * `changed` triggers lands.
   */
  private async serve(uri: vscode.Uri, next: Text): Promise<void> {
    const key = uri.toString();
    const document = openDocument(uri);
    if (document === undefined) {
      return;
    }
    // VS Code applies no edit, so raises no event, for a re-read of the same text.
    if (pageText(next) === document.getText()) {
      this.served.set(key, next);
      return;
    }
    const updated = new Promise<void>((resolve) => {
      const listeners = [
        vscode.workspace.onDidChangeTextDocument((event) => event.document === document && done()),
        vscode.workspace.onDidCloseTextDocument((closed) => closed === document && done()),
      ];
      function done(): void {
        for (const listener of listeners) {
          listener.dispose();
        }
        resolve();
      }
    });
    this.pending.set(key, next);
    this.changed.fire(uri);
    await updated;
    // Left by a close before the re-read, it would be served stale on the next open.
    this.pending.delete(key);
  }

  /**
   * Re-render `uri` from the repository if a document of it is open. A failure is shown on the
   * page, which no longer shows what is there, rather than reported: nothing the user did just now
   * failed.
   */
  private refresh(uri: vscode.Uri): Promise<void> {
    return this.update(uri, async () => {
      if (openDocument(uri) === undefined) {
        return;
      }
      const page = await this.render(uri).catch((error: unknown): Text => ({
        lines: [{ segments: [{ text: `unavailable (${errorMessage(error)})`, tag: "Muted" }] }],
        folds: [],
        cursor: 0,
      }));
      await this.serve(uri, page);
    });
  }

  /** Re-render every open page, as the repository may have changed underneath them. */
  async refreshOpen(): Promise<void> {
    const pages = vscode.workspace.textDocuments.filter((document) => document.uri.scheme === SCHEME);
    await Promise.all(pages.map((document) => this.refresh(document.uri)));
  }

  /**
   * Re-render the pages coming into view among `editors`, which may have missed a change nothing
   * reports, such as an edit to another workspace's files.
   */
  async refreshArrivals(editors: readonly vscode.TextEditor[]): Promise<void> {
    const uris = editors.map((editor) => editor.document.uri);
    const arrivals = uris.filter((uri) => uri.scheme === SCHEME && !this.onScreen.has(uri.toString()));
    this.onScreen = new Set(uris.map((uri) => uri.toString()));
    await Promise.all(arrivals.map((uri) => this.refresh(uri)));
  }

  /**
   * Render the pages VS Code kept open through an extension host restart, which the new host has
   * no render of, so their targets, folds and colours work without reopening them.
   */
  async revive(): Promise<void> {
    this.onScreen = new Set(vscode.window.visibleTextEditors.map((editor) => editor.document.uri.toString()));
    await this.refreshOpen();
    for (const editor of vscode.window.visibleTextEditors) {
      this.decorate(editor);
    }
  }

  provideDocumentLinks(document: vscode.TextDocument): vscode.DocumentLink[] {
    const page = this.page(document.uri);
    if (page === undefined) {
      return [];
    }
    return [...placed(page)].flatMap(({ segment, range }) => {
      const route = targetRoute(segment.target);
      return route === undefined ? [] : [new vscode.DocumentLink(range, openPageUri(route))];
    });
  }

  provideFoldingRanges(document: vscode.TextDocument): vscode.FoldingRange[] {
    const page = this.page(document.uri);
    return (page?.folds ?? []).map((fold) => new vscode.FoldingRange(fold.start, fold.end));
  }

  page(uri: vscode.Uri): Text | undefined {
    return this.served.get(uri.toString());
  }

  private startSelection(uri: vscode.Uri): vscode.Selection {
    const page = this.page(uri);
    if (page === undefined) {
      throw new Error(`${uri.toString()} is not rendered`);
    }
    const start = new vscode.Position(page.cursor, 0);
    return new vscode.Selection(start, start);
  }

  rememberSelection({ document, selection }: vscode.TextEditor): void {
    this.selections.set(document.uri.toString(), selection);
  }

  decorate(editor: vscode.TextEditor): void {
    const page = this.page(editor.document.uri);
    if (page === undefined) {
      return;
    }
    const tagged = [...placed(page)].flatMap(({ segment, range }) =>
      segment.tag === undefined ? [] : [{ tag: segment.tag, range }],
    );
    const ranges = Map.groupBy(tagged, ({ tag }) => tag);
    for (const tag of TAGS) {
      editor.setDecorations(
        this.decorations[tag],
        (ranges.get(tag) ?? []).map(({ range }) => range),
      );
    }
  }

  active(): ActivePage | undefined {
    const editor = vscode.window.activeTextEditor;
    return editor?.document.uri.scheme === SCHEME ? new TextPage(this, editor) : undefined;
  }

  async open(route: Route): Promise<void> {
    const uri = routeUri(route);
    // A page not yet open is rendered as it opens.
    if (openDocument(uri) !== undefined) {
      await this.refresh(uri);
      this.onScreen.add(uri.toString());
    }
    await replacingActive(async () => {
      const document = await inPageLanguage(await vscode.workspace.openTextDocument(uri));
      const selection = this.selections.get(uri.toString()) ?? this.startSelection(uri);
      this.decorate(await vscode.window.showTextDocument(document, { preview: false, selection }));
    });
  }
}

/**
 * The rows the selections span, top down, or the cursor's row when nothing is selected. A
 * selection ending at the start of a line has not taken that line in.
 */
function selectedRows(selections: readonly vscode.Selection[]): number[] {
  const rows = new Set<number>();
  for (const { start, end } of selections) {
    const last = end.character === 0 && end.line > start.line ? end.line - 1 : end.line;
    for (let row = start.line; row <= last; row++) {
      rows.add(row);
    }
  }
  return [...rows].sort((a, b) => a - b);
}

/** A page in a text editor, whose cursor and selections say what is acted on. */
class TextPage implements ActivePage {
  readonly route: Route;

  constructor(
    private readonly pages: TextPages,
    private readonly editor: vscode.TextEditor,
  ) {
    this.route = parseRoute(editor.document.uri);
  }

  private get text(): Text {
    const { uri } = this.editor.document;
    const text = this.pages.page(uri);
    if (text === undefined) {
      throw new Error(`${uri.toString()} is not rendered`);
    }
    return text;
  }

  get selecting(): boolean {
    return this.editor.selections.some((selection) => !selection.isEmpty);
  }

  /** What the selected rows lead to, top down, or the cursor's row when nothing is selected. */
  private selectedTargets(): Target[] {
    return selectedRows(this.editor.selections).flatMap((row) => this.text.lines[row]?.target ?? []);
  }

  change(): ChangeId | undefined {
    if (this.route.kind !== "Home") {
      return this.route.change;
    }
    const target = targetAt(this.text, this.editor.selection.active);
    return target?.kind === "Change" ? target.change : undefined;
  }

  selectedChanges(): ChangeId[] | undefined {
    if (this.route.kind !== "Home" || !this.selecting) {
      return undefined;
    }
    const targets = this.selectedTargets().flatMap((target) =>
      target.kind === "Change" && target.land === undefined ? [target] : [],
    );
    if (targets.length === 0) {
      throw new Error("no change is selected, other than as it landed");
    }
    const changes = targets.filter(({ context }) => !context).map(({ change }) => change);
    if (changes.length === 0) {
      throw new Error("only changes shown as context are selected");
    }
    return [...new Set(changes)];
  }

  async selectedFiles(): Promise<ChangedFile[]> {
    const { route } = this;
    if (route.kind !== "Files") {
      throw new Error(`the ${pageKind(route)} page lists no files`);
    }
    const files = this.selectedTargets().flatMap((target) =>
      target.kind === "Diff" && target.view === route.view ? target.files : [],
    );
    if (files.length === 0) {
      throw new Error("no file is selected");
    }
    // A folder's row repeats the files on the rows under it.
    return [...new Map(files.map((file) => [file.path, file])).values()];
  }

  async follow(cabaret: Cabaret): Promise<void> {
    const target = targetAt(this.text, this.editor.selection.active);
    const route = targetRoute(target);
    if (route !== undefined) {
      await this.pages.open(route);
      return;
    }
    switch (target?.kind) {
      case "Diff":
        await openFileDiffs(cabaret, target.view, target, target.files);
        break;
      case "Line":
        await followLine(target);
        break;
      case "Title":
        await editTitle(cabaret, this.pages, target.change);
        break;
      case "Description":
        await editDescription(target.change);
        break;
      case "Owners":
        await vscode.commands.executeCommand("cabaret.addOwner");
        break;
    }
  }

  reveal(change: ChangeId): boolean {
    const row = this.text.lines.findIndex(({ target }) => target?.kind === "Change" && target.change === change);
    if (row === -1) {
      return false;
    }
    const { document, selection } = this.editor;
    const position = document.validatePosition(new vscode.Position(row, selection.active.character));
    this.editor.selection = new vscode.Selection(position, position);
    this.editor.revealRange(new vscode.Range(position, position));
    return true;
  }
}
