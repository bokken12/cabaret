import {
  Cabaret,
  type ChangedFile,
  type ChangeId,
  type Page,
  type RepoPath,
  type RevisionId,
  type Refused,
  type SafeguardKind,
  type Segment,
  type Tag,
  type Target,
  type DiffView,
  type HomeSection,
  type Route,
  type WorkspaceId,
} from "@cabaret/node";
import * as vscode from "vscode";

// TODO-someday(joel): ensure unicode glyph appearance is okay on linux and windows.

const SCHEME = "cabaret";
const BLOB_SCHEME = "cabaret-blob";
const DESCRIPTION_SCHEME = "cabaret-description";
/** The language of pages, whose `configurationDefaults` close line gaps in their box drawing. */
const PAGE_LANGUAGE = "cabaret";

/** The cabaret workspace this window is open on. */
function workspaceFolder(): vscode.Uri {
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri;
  if (folder === undefined) {
    throw new Error("no workspace folder open");
  }
  return folder;
}

let session: { dir: string; cabaret: Cabaret } | undefined;

function openCabaret(): Cabaret {
  const dir = workspaceFolder().fsPath;
  if (session?.dir !== dir) {
    session = { dir, cabaret: new Cabaret(dir) };
  }
  return session.cabaret;
}

/** Every `DiffView`; the `satisfies` stops compiling until a new view is listed here. */
const DIFF_VIEWS = Object.keys({ diff: true, review: true, workspace: true } satisfies Record<DiffView, true>);

function isDiffView(text: string | null | undefined): text is DiffView {
  return DIFF_VIEWS.some((view) => view === text);
}

/** The views whose sides are both committed. */
type CommittedView = Exclude<DiffView, "workspace">;

/** Every `HomeSection`; the `satisfies` stops compiling until a new section is listed here. */
const HOME_SECTIONS = Object.keys({ review: true, owned: true, workspaces: true } satisfies Record<HomeSection, true>);

function isHomeSection(text: string | undefined): text is HomeSection {
  return HOME_SECTIONS.some((section) => section === text);
}

const HOME: Route = { kind: "Home", section: "review" };

/** What kind of page `route` opens, as its URI and the `cabaret.page` context name it. */
function pageKind(route: Route): "home" | "show" | DiffView | "land" | "landed" {
  switch (route.kind) {
    case "Home":
      return "home";
    case "Show":
      return "show";
    case "Files":
      return route.view;
    case "Land":
      return "land";
    case "LandFiles":
      return "landed";
  }
}

/** A land's pages name its commit before its change, which ends the path as every change's does. */
function routeUri(route: Route): vscode.Uri {
  const rest =
    route.kind === "Home"
      ? route.section
      : route.kind === "Land" || route.kind === "LandFiles"
        ? `${route.commit}/${route.change}`
        : route.change;
  return vscode.Uri.from({ scheme: SCHEME, path: `/${pageKind(route)}/${rest}` });
}

function parseRoute(uri: vscode.Uri): Route {
  const [, kind, rest] = /^\/([^/]+)\/(.+)$/.exec(uri.path) ?? [];
  if (kind === "home" && isHomeSection(rest)) {
    return { kind: "Home", section: rest };
  }
  if (kind === "show" && rest !== undefined) {
    return { kind: "Show", change: rest };
  }
  if (isDiffView(kind) && rest !== undefined) {
    return { kind: "Files", view: kind, change: rest };
  }
  const [, commit, change] = /^([^/]+)\/(.+)$/.exec(rest ?? "") ?? [];
  if ((kind === "land" || kind === "landed") && commit !== undefined && change !== undefined) {
    return { kind: kind === "land" ? "Land" : "LandFiles", change, commit };
  }
  throw new Error(`unknown page ${uri.toString()}`);
}

/** A file in the workspace, as Enter on a file diff leads to. */
type Location = { kind: "file"; path: RepoPath; line: number };

type Destination = Route | Location;

async function openFile({ path, line }: Location): Promise<void> {
  const position = new vscode.Position(line, 0);
  await vscode.window.showTextDocument(vscode.Uri.joinPath(workspaceFolder(), path), {
    selection: new vscode.Range(position, position),
  });
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Sync with origin every `cabaret.vscode.syncInterval` seconds, so that others' changes show up
 * without anyone asking; the refs they move refresh the pages.
 */
function syncPeriodically(): vscode.Disposable {
  let stopped = false;
  let next: NodeJS.Timeout | undefined;
  // An unreachable origin fails every sync, so report only the first of a run of failures.
  let failing = false;
  const sync = async () => {
    const cabaret = openCabaret();
    const seconds = cabaret.syncInterval();
    if (stopped || seconds === null || !cabaret.hasOrigin()) {
      return;
    }
    try {
      await cabaret.sync();
      failing = false;
    } catch (error) {
      if (!failing) {
        void vscode.window.showErrorMessage(`Cabaret: syncing with origin failed: ${errorMessage(error)}`);
      }
      failing = true;
    }
    if (!stopped) {
      next = setTimeout(() => void reporting(sync), seconds * 1000);
    }
  };
  void reporting(sync);
  return new vscode.Disposable(() => {
    stopped = true;
    clearTimeout(next);
  });
}

function pageText(page: Page): string {
  return page.lines.map((line) => `${line.segments.map((segment) => segment.text).join("")}\n`).join("");
}

/** Every segment with its range in the rendered text. */
function* placed(page: Page): Generator<{ segment: Segment; range: vscode.Range }> {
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
function targetAt(page: Page, position: vscode.Position): Target | undefined {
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

/** Whether a tab shows one of our pages, file diffs or multi-file diffs. */
function isCabaretTab(tab: vscode.Tab): boolean {
  const input = tab.input;
  return (input instanceof vscode.TabInputText && input.uri.scheme === SCHEME) || tabFileDiffs(tab).length > 0;
}

/** A side of a two-sided diff that is one of our blobs; a file diff of ours has at least one. */
function blobSide(input: vscode.TabInputTextDiff): vscode.Uri | undefined {
  return [input.modified, input.original].find((uri) => uri.scheme === BLOB_SCHEME);
}

/** The file diffs of ours a tab shows, with their sides: one in a diff, several in a multi-file diff. */
function tabFileDiffs(tab: vscode.Tab | undefined): { sides: vscode.TabInputTextDiff; diff: FileDiff }[] {
  const input = tab?.input;
  const inputs =
    input instanceof vscode.TabInputTextDiff
      ? [input]
      : input instanceof vscode.TabInputTextMultiDiff
        ? input.textDiffs
        : [];
  const blobs = inputs.map(blobSide);
  if (blobs.every((blob) => blob === undefined)) {
    return [];
  }
  return inputs.map((sides, index) => {
    const blob = blobs[index];
    if (blob === undefined) {
      throw new Error(`${sides.modified.toString()} is diffed alongside cabaret files but is not one`);
    }
    return { sides, diff: blobFileDiff(blob) };
  });
}

/**
 * `open` something, then close the cabaret tab it was opened from unless it was reopened: moving
 * around cabaret replaces the view, as in a browser, rather than piling up tabs.
 */
async function replacingActive(open: () => Promise<void>): Promise<void> {
  const from = vscode.window.tabGroups.activeTabGroup.activeTab;
  await open();
  if (from !== undefined && isCabaretTab(from) && from !== vscode.window.tabGroups.activeTabGroup.activeTab) {
    await vscode.window.tabGroups.close(from);
  }
}

/** `document`, in the page language if it is a page. */
async function inPageLanguage(document: vscode.TextDocument): Promise<vscode.TextDocument> {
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
class PageProvider
  implements
    vscode.TextDocumentContentProvider,
    vscode.DocumentLinkProvider,
    vscode.FoldingRangeProvider,
    vscode.Disposable
{
  private readonly served = new Map<string, Page>();
  /** What to serve on the re-read that `changed` triggers. */
  private readonly pending = new Map<string, Page>();
  /** Each page's latest update, so that updates are served in the order they were started. */
  private readonly updates = new Map<string, Promise<void>>();
  /** The pages on screen, to tell those coming into view. */
  private onScreen = new Set<string>();
  /** Started with the first page rendered, as a window not on a repository has none to watch or sync with. */
  private watcher: vscode.Disposable | undefined;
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

  dispose(): void {
    this.changed.dispose();
    this.watcher?.dispose();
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
  private async render(uri: vscode.Uri): Promise<Page> {
    const route = parseRoute(uri);
    this.watcher ??= vscode.Disposable.from(this.watchRepository(), syncPeriodically());
    return openCabaret().page(route);
  }

  /**
   * Refresh open pages whenever the repository's refs move, which every change to what they show
   * does, from this window or elsewhere.
   */
  private watchRepository(): vscode.Disposable {
    // TODO-someday(joel): uncommitted edits move no ref, so the workspace page of a workspace no
    // window saves into waits to come into view.
    const refs = new vscode.RelativePattern(
      vscode.Uri.file(openCabaret().commonDir()),
      "{HEAD,packed-refs,refs/**,worktrees/*/HEAD}",
    );
    const watcher = vscode.workspace.createFileSystemWatcher(refs);
    let settling: NodeJS.Timeout | undefined;
    // One transaction writes several refs, so refresh once they settle.
    const settle = () => {
      clearTimeout(settling);
      settling = setTimeout(() => void reporting(() => this.refreshOpen()), 100);
    };
    return vscode.Disposable.from(
      watcher,
      watcher.onDidCreate(settle),
      watcher.onDidChange(settle),
      watcher.onDidDelete(settle),
      new vscode.Disposable(() => clearTimeout(settling)),
    );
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
  private async serve(uri: vscode.Uri, next: Page): Promise<void> {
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
      const page = await this.render(uri).catch((error: unknown): Page => ({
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

  page(uri: vscode.Uri): Page | undefined {
    return this.served.get(uri.toString());
  }

  targetUnderCursor(editor: vscode.TextEditor): Target | undefined {
    const page = this.page(editor.document.uri);
    return page === undefined ? undefined : targetAt(page, editor.selection.active);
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

  /** Re-render `route` from the repository and show it. */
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

  async show(destination: Destination): Promise<void> {
    if (destination.kind === "file") {
      await openFile(destination);
    } else {
      await this.open(destination);
    }
  }
}

/** A diff of a change: one of its views as it now is, or what the land that `land` made brought. */
type Diffed = { view: DiffView } | { view: "landed"; land: RevisionId };

function sameDiffed(one: Diffed, other: Diffed): boolean {
  return one.view === other.view && (one.view !== "landed" || (other.view === "landed" && one.land === other.land));
}

/** The page listing the files `diffed` of `change`. */
function filesRoute(diffed: Diffed, change: ChangeId): Route {
  return diffed.view === "landed"
    ? { kind: "LandFiles", change, commit: diffed.land }
    : { kind: "Files", view: diffed.view, change };
}

/** The files `diffed` of `change`, in the order its page lists them. */
async function diffedFiles(cabaret: Cabaret, diffed: Diffed, change: ChangeId): Promise<ChangedFile[]> {
  return diffed.view === "landed"
    ? (await cabaret.landDiff(change, diffed.land, [])).files.map(({ file }) => file)
    : cabaret.viewFiles(change, diffed.view);
}

/**
 * One file of a change's `view`, as a two-sided diff shows it. The `tip` is the change's when the
 * diff was opened, so an action on the diff acts on what it shows even once the change moves on.
 */
type FileDiff = Diffed & { change: ChangeId; path: RepoPath; tip: RevisionId };

/** The files of a diff tab: one for a two-sided diff, several for a multi-file diff. */
type FilesDiff = Diffed & { change: ChangeId; tip: RevisionId; paths: [RepoPath, ...RepoPath[]] };

/**
 * `cabaret-blob:/<blob path>?view=<view>[&land=<rev>]&change=<id>&path=<path>&tip=<rev>[&revision=<rev>]`:
 * the text at `blobPath` in that revision, or empty with no revision, as one side of the file diff
 * the query names. The blob's own path differs from the diff's for the before side of a rename.
 */
function blobUri(diff: FileDiff, revision: RevisionId | undefined, blobPath: RepoPath): vscode.Uri {
  const query = new URLSearchParams(diff);
  if (revision !== undefined) {
    query.set("revision", revision);
  }
  return vscode.Uri.from({ scheme: BLOB_SCHEME, path: `/${blobPath}`, query: query.toString() });
}

/** The file diff a blob is a side of. */
function blobFileDiff(uri: vscode.Uri): FileDiff {
  const query = new URLSearchParams(uri.query);
  const [view, change, path, tip] = [query.get("view"), query.get("change"), query.get("path"), query.get("tip")];
  const land = query.get("land");
  const diffed: Diffed | undefined =
    view === "landed" && land !== null ? { view, land } : isDiffView(view) ? { view } : undefined;
  if (diffed === undefined || change === null || path === null || tip === null) {
    throw new Error(`${uri.toString()} names no file diff`);
  }
  return { ...diffed, change, path, tip };
}

class BlobProvider implements vscode.TextDocumentContentProvider {
  async provideTextDocumentContent(uri: vscode.Uri): Promise<string> {
    const revision = new URLSearchParams(uri.query).get("revision");
    return revision === null ? "" : ((await openCabaret().blob(revision, uri.path.slice(1))) ?? "");
  }
}

/** `cabaret-description:/<change>.md`: the change's description, as markdown. */
function descriptionUri(change: ChangeId): vscode.Uri {
  return vscode.Uri.from({ scheme: DESCRIPTION_SCHEME, path: `/${change}.md` });
}

function descriptionChange(uri: vscode.Uri): ChangeId {
  const [, change] = /^\/(.+)\.md$/.exec(uri.path) ?? [];
  if (change === undefined) {
    throw new Error(`${uri.toString()} names no change`);
  }
  return change;
}

/**
 * Serves each change's description as a file to edit in place, with a save written to the
 * change's metadata. Descriptions never change underneath an editor as far as VS Code can tell,
 * so a save always goes through rather than raising a conflict.
 */
class DescriptionProvider implements vscode.FileSystemProvider {
  readonly onDidChangeFile = new vscode.EventEmitter<vscode.FileChangeEvent[]>().event;

  watch(): vscode.Disposable {
    return new vscode.Disposable(() => undefined);
  }

  async stat(uri: vscode.Uri): Promise<vscode.FileStat> {
    return { type: vscode.FileType.File, ctime: 0, mtime: 0, size: (await this.readFile(uri)).byteLength };
  }

  async readFile(uri: vscode.Uri): Promise<Uint8Array> {
    const { description } = await openCabaret().change(descriptionChange(uri));
    return Buffer.from(description ?? "");
  }

  async writeFile(uri: vscode.Uri, content: Uint8Array): Promise<void> {
    const change = descriptionChange(uri);
    const text = Buffer.from(content).toString();
    await openCabaret().setDescription(change, text.trim() === "" ? undefined : text);
  }

  readDirectory(): never {
    throw vscode.FileSystemError.NoPermissions();
  }

  createDirectory(): never {
    throw vscode.FileSystemError.NoPermissions();
  }

  delete(): never {
    throw vscode.FileSystemError.NoPermissions();
  }

  rename(): never {
    throw vscode.FileSystemError.NoPermissions();
  }
}

/**
 * `files` as `diffed` of `change`, as two-sided diffs, every side read at one tip; files no longer
 * in the diff are left out.
 */
async function fileDiffSides(
  cabaret: Cabaret,
  diffed: Diffed,
  change: ChangeId,
  files: ChangedFile[],
): Promise<{ before: vscode.Uri; after: vscode.Uri }[]> {
  const paths = files.map((file) => file.path);
  const { tip, files: diffs } = await (diffed.view === "landed"
    ? cabaret.landDiff(change, diffed.land, paths)
    : cabaret.viewDiff(change, diffed.view, paths));
  return diffs.map(({ file, before, after }) => {
    const diff: FileDiff = { ...diffed, change, path: file.path, tip };
    const from = "from" in file ? file.from : file.path;
    return { before: blobUri(diff, before, from), after: blobUri(diff, after, file.path) };
  });
}

function diffTitle(subject: string, { view }: Diffed, change: ChangeId): string {
  const note = { diff: "", review: ", unreviewed", workspace: ", uncommitted", landed: ", as landed" }[view];
  return `${subject} (${change}${note})`;
}

async function openFileDiff(cabaret: Cabaret, diffed: Diffed, change: ChangeId, file: ChangedFile): Promise<void> {
  const [sides] = await fileDiffSides(cabaret, diffed, change, [file]);
  if (sides === undefined) {
    throw new Error(`${file.path} is no longer in ${change}'s ${diffed.view}`);
  }
  const { before, after } = sides;
  // Pinned: a preview would take over the tab about to be closed.
  const options = { preview: false } satisfies vscode.TextDocumentShowOptions;
  await replacingActive(async () => {
    await vscode.commands.executeCommand("vscode.diff", before, after, diffTitle(file.path, diffed, change), options);
  });
}

/** Several files `diffed` of a change in one multi-file diff; a lone file in a plain file diff. */
async function openFileDiffs(cabaret: Cabaret, diffed: Diffed, change: ChangeId, files: ChangedFile[]): Promise<void> {
  const [only, ...rest] = files;
  if (only === undefined) {
    throw new Error(`no files of ${change} to diff`);
  }
  if (rest.length === 0) {
    await openFileDiff(cabaret, diffed, change, only);
    return;
  }
  const sides = await fileDiffSides(cabaret, diffed, change, files);
  if (sides.length === 0) {
    throw new Error(`${words(files.map((file) => file.path))} is no longer in ${change}'s ${diffed.view}`);
  }
  const resources = sides.map(({ before, after }) => [after, before, after]);
  await replacingActive(async () => {
    await vscode.commands.executeCommand(
      "vscode.changes",
      diffTitle(`${sides.length} files`, diffed, change),
      resources,
    );
    // Pinned, as `vscode.changes` offers no option to open it so.
    await vscode.commands.executeCommand("workbench.action.keepEditor");
  });
}

/**
 * A link opening `route` through `cabaret.openPage`, so that a click replaces the page as Enter
 * does rather than opening beside it.
 */
function openPageUri(route: Route): vscode.Uri {
  const query = JSON.stringify([routeUri(route).toString()]);
  return vscode.Uri.from({ scheme: "command", path: "cabaret.openPage", query });
}

/** The page a target leads to, for those that lead to one. */
function targetRoute(target: Target | undefined): Route | undefined {
  switch (target?.kind) {
    case "Change":
      return { kind: "Show", change: target.change };
    case "Files":
    case "Home":
    case "Land":
    case "LandFiles":
      return target;
    default:
      return undefined;
  }
}

async function follow(cabaret: Cabaret, provider: PageProvider, target: Target): Promise<void> {
  switch (target.kind) {
    case "Change":
      await provider.open({ kind: "Show", change: target.change });
      break;
    case "Files":
    case "Home":
    case "Land":
    case "LandFiles":
      await provider.open(target);
      break;
    case "Diff":
      await openFileDiffs(cabaret, { view: target.view }, target.change, target.files);
      break;
    case "LandDiff":
      await openFileDiffs(cabaret, { view: "landed", land: target.commit }, target.change, target.files);
      break;
    case "Title":
      await editTitle(cabaret, provider, target.change);
      break;
    case "Description":
      await editDescription(target.change);
      break;
    case "Owners":
      await vscode.commands.executeCommand("cabaret.addOwner");
      break;
  }
}

async function editDescription(change: ChangeId): Promise<void> {
  await vscode.window.showTextDocument(descriptionUri(change));
}

/** Titles are one line, so they are edited in an input box rather than a buffer like descriptions. */
async function editTitle(cabaret: Cabaret, provider: PageProvider, change: ChangeId): Promise<void> {
  const { title } = await cabaret.change(change);
  const edited = (
    await vscode.window.showInputBox({
      title: `Cabaret: Edit Title of ${change}`,
      value: title,
      prompt: "Title of the change, blank for none",
      ignoreFocusOut: true,
    })
  )?.trim();
  if (edited === undefined || edited === (title ?? "")) {
    return;
  }
  await cabaret.setTitle(change, edited === "" ? undefined : edited);
  await provider.refreshOpen();
}

/** The change a page is about: on the home page the one under the cursor, else the page's own. */
function pageChange(provider: PageProvider, editor: vscode.TextEditor): ChangeId | undefined {
  const route = parseRoute(editor.document.uri);
  if (route.kind !== "Home") {
    return route.change;
  }
  const target = provider.targetUnderCursor(editor);
  return target?.kind === "Change" ? target.change : undefined;
}

function activePage(): vscode.TextEditor | undefined {
  const editor = vscode.window.activeTextEditor;
  return editor?.document.uri.scheme === SCHEME ? editor : undefined;
}

/** The files the active tab diffs, if it is a file diff or multi-file diff of ours. */
function activeFilesDiff(): FilesDiff | undefined {
  const [first, ...rest] = tabFileDiffs(vscode.window.tabGroups.activeTabGroup.activeTab).map(({ diff }) => diff);
  if (first === undefined) {
    return undefined;
  }
  const { change, tip } = first;
  const stray = rest.find((diff) => !sameDiffed(diff, first) || diff.change !== change || diff.tip !== tip);
  if (stray !== undefined) {
    throw new Error(`${stray.path} is not in the ${first.view} of ${change} at ${tip} like the rest of its tab`);
  }
  const { path, ...diffed } = first;
  return { ...diffed, paths: [path, ...rest.map((diff) => diff.path)] };
}

/** The file diff holding the cursor on the active tab: in a multi-file diff, the focused file's. */
function focusedFileDiff(): FileDiff | undefined {
  const diffs = tabFileDiffs(vscode.window.tabGroups.activeTabGroup.activeTab);
  const cursor = vscode.window.activeTextEditor?.document.uri.toString();
  const focused =
    diffs.length === 1
      ? diffs[0]
      : diffs.find(({ sides }) => [sides.original, sides.modified].some((uri) => uri.toString() === cursor));
  return focused?.diff;
}

type PageKind = ReturnType<typeof pageKind> | "file";

/** The pages whose `!` keys act on their change; the workspace page's commit its files instead. */
const ACTS_ON_CHANGE: PageKind[] = ["home", "show", "diff", "review"];

/**
 * Expose the active page's kind as the `cabaret.page` context, on a file diff its view as
 * `cabaret.view`, and whether its `!` keys act on its change as `cabaret.actsOnChange`, so
 * keybindings can scope to pages.
 */
function updatePageContext(): void {
  const filesDiff = activeFilesDiff();
  const editor = activePage();
  const kind: PageKind | undefined =
    filesDiff !== undefined ? "file" : editor === undefined ? undefined : pageKind(parseRoute(editor.document.uri));
  vscode.commands.executeCommand("setContext", "cabaret.page", kind);
  vscode.commands.executeCommand("setContext", "cabaret.view", filesDiff?.view);
  const actsOnChange = kind !== undefined && ACTS_ON_CHANGE.includes(kind);
  vscode.commands.executeCommand("setContext", "cabaret.actsOnChange", actsOnChange);
}

/**
 * The scope enclosing a page: a change's diffs sit in its show page, which sits in home; what a
 * land brought sits in the land, which sits in the change as it now is.
 */
function enclosing(route: Route): Route | undefined {
  switch (route.kind) {
    case "Home":
      return undefined;
    case "Show":
      return HOME;
    case "Files":
    case "Land":
      return { kind: "Show", change: route.change };
    case "LandFiles":
      return { kind: "Land", change: route.change, commit: route.commit };
  }
}

/**
 * The change the active file diff or page is about, or a workspace file's checked-out one; where
 * nothing on screen implies a change, one picked by the user, undefined if they decline.
 */
async function activeChange(cabaret: Cabaret, provider: PageProvider): Promise<ChangeId | undefined> {
  return (await impliedChange(cabaret, provider)) ?? pickChange(cabaret, "Cabaret: Choose Change");
}

/** A new change with no parent in view most often wants to start off trunk, so skip the picker. */
async function parentForNewChange(cabaret: Cabaret, provider: PageProvider): Promise<ChangeId> {
  return (await impliedChange(cabaret, provider)) ?? cabaret.trunk();
}

async function impliedChange(cabaret: Cabaret, provider: PageProvider): Promise<ChangeId | undefined> {
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined) {
    return filesDiff.change;
  }
  const editor = vscode.window.activeTextEditor;
  if (editor === undefined) {
    return undefined;
  }
  if (editor.document.uri.scheme === SCHEME) {
    return pageChange(provider, editor);
  }
  if (editor.document.uri.scheme === DESCRIPTION_SCHEME) {
    return descriptionChange(editor.document.uri);
  }
  return vscode.workspace.getWorkspaceFolder(editor.document.uri) === undefined
    ? undefined
    : ((await cabaret.currentChange()) ?? undefined);
}

/** `run` on the change the active page is about, or one the user picks; nothing if they decline. */
function onChange(
  name: string,
  provider: PageProvider,
  run: (cabaret: Cabaret, change: ChangeId) => Promise<void>,
): vscode.Disposable {
  return command(name, async (cabaret) => {
    const change = await activeChange(cabaret, provider);
    if (change !== undefined) {
      await run(cabaret, change);
    }
  });
}

/** The row leading to `change`, if the page draws it. */
function rowOf(page: Page, change: ChangeId): number | undefined {
  const row = page.lines.findIndex((line) => line.target?.kind === "Change" && line.target.change === change);
  return row === -1 ? undefined : row;
}

type Direction = "up" | "down";

/**
 * `d`/`r`: the change's diff or review page, or from a file diff of the other committed view,
 * the same files seen in `view`; files with nothing left in `view` are dropped, and with none
 * left it falls back to the page.
 */
async function switchView(cabaret: Cabaret, provider: PageProvider, view: CommittedView): Promise<void> {
  const page = activePage();
  const route = page === undefined ? undefined : parseRoute(page.document.uri);
  // A land has the one diff: what it brought.
  if (route?.kind === "Land" && view === "diff") {
    await provider.open({ ...route, kind: "LandFiles" });
    return;
  }
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined && (filesDiff.view === "diff" || filesDiff.view === "review")) {
    const { change, paths } = filesDiff;
    const files = (await cabaret.viewFiles(change, view)).filter((file) => paths.includes(file.path));
    const missing = paths.filter((path) => !files.some((file) => file.path === path));
    if (missing.length > 0) {
      vscode.window.setStatusBarMessage(
        `Cabaret: ${words(missing)} has nothing ${view === "review" ? "unreviewed" : "changed"} in ${change}`,
        3000,
      );
    }
    await (files.length === 0
      ? provider.open({ kind: "Files", view, change })
      : openFileDiffs(cabaret, { view }, change, files));
    return;
  }
  const change = await activeChange(cabaret, provider);
  if (change !== undefined) {
    await provider.open({ kind: "Files", view, change });
  }
}

/** On a file diff, `^`/`$` go to the file above or below its files in the same diff of the change. */
async function stepFile(cabaret: Cabaret, filesDiff: FilesDiff, direction: Direction): Promise<void> {
  const { change, paths } = filesDiff;
  const files = await diffedFiles(cabaret, filesDiff, change);
  const shown = (file: ChangedFile) => paths.includes(file.path);
  const index = direction === "up" ? files.findIndex(shown) : files.findLastIndex(shown);
  const edge = files[index];
  if (edge === undefined) {
    throw new Error(`${words(paths)} is no longer in ${change}'s diff`);
  }
  const file = files[direction === "up" ? index - 1 : index + 1];
  if (file === undefined) {
    const end = direction === "up" ? "first" : "last";
    vscode.window.setStatusBarMessage(`Cabaret: ${edge.path} is the ${end} file in ${change}`, 3000);
    return;
  }
  await openFileDiff(cabaret, filesDiff, change, file);
}

/**
 * Step from the change the active page is about to one of its parents or children: on the home
 * page by moving the cursor onto its row, or opening it when it is not drawn there; on a change's
 * page by opening the same kind of page for it. On a file diff, step between the change's files.
 */
async function step(cabaret: Cabaret, provider: PageProvider, direction: Direction): Promise<void> {
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined) {
    await stepFile(cabaret, filesDiff, direction);
    return;
  }
  const editor = activePage();
  if (editor === undefined) {
    return;
  }
  const from = pageChange(provider, editor);
  if (from === undefined) {
    return;
  }
  const relation = direction === "up" ? "parents" : "children";
  const candidates = [...(direction === "up" ? (await cabaret.change(from)).parents : await cabaret.children(from))];
  if (candidates.length === 0) {
    vscode.window.setStatusBarMessage(`Cabaret: ${from} has no ${relation}`, 3000);
    return;
  }
  const to =
    candidates.length === 1
      ? candidates[0]
      : (
          await vscode.window.showQuickPick(await changeItems(cabaret, candidates), {
            title: `Cabaret: ${relation} of ${from}`,
          })
        )?.change;
  if (to === undefined) {
    return;
  }
  const route = parseRoute(editor.document.uri);
  // A land is of its own change alone, so stepping off it leads to the other as it now is.
  if (route.kind === "Land" || route.kind === "LandFiles") {
    await provider.open({ kind: "Show", change: to });
    return;
  }
  if (route.kind !== "Home") {
    await provider.open({ ...route, change: to });
    return;
  }
  const page = provider.page(editor.document.uri);
  const row = page === undefined ? undefined : rowOf(page, to);
  if (row === undefined) {
    await provider.open({ kind: "Show", change: to });
    return;
  }
  const position = editor.document.validatePosition(new vscode.Position(row, editor.selection.active.character));
  editor.selection = new vscode.Selection(position, position);
  editor.revealRange(new vscode.Range(position, position));
}

type ChangeItem = vscode.QuickPickItem & { change: ChangeId };

/** Picker entries named by title, with the id dimmed beside it to tell apart changes titled alike. */
async function changeItems(cabaret: Cabaret, changes: Iterable<ChangeId>, current?: ChangeId): Promise<ChangeItem[]> {
  const titles = await cabaret.titles();
  return [...changes].map((change) => {
    const title = titles[change];
    const notes = [title === undefined ? undefined : change, change === current ? "current" : undefined];
    return { label: title ?? change, description: notes.filter((note) => note !== undefined).join(" · "), change };
  });
}

async function pickChange(cabaret: Cabaret, title: string): Promise<ChangeId | undefined> {
  const items = await changeItems(cabaret, await cabaret.changes(), (await cabaret.currentChange()) ?? undefined);
  const picked = await vscode.window.showQuickPick(items, {
    title,
    placeHolder: items.length === 0 ? "no changes" : undefined,
  });
  return picked?.change;
}

async function reporting(run: () => Promise<void>): Promise<void> {
  try {
    await run();
  } catch (error) {
    vscode.window.showErrorMessage(`Cabaret: ${errorMessage(error)}`);
  }
}

function command(name: string, run: (cabaret: Cabaret) => Promise<void>): vscode.Disposable {
  return vscode.commands.registerCommand(name, () => reporting(() => run(openCabaret())));
}

/**
 * What a window opened on another workspace should show first, in global state since a new
 * window starts its own extension host. Dated, as the window never starts when the folder is
 * already open elsewhere, and a handoff must not surprise a later start.
 */
type Handoff = { destination: Destination; at: number };

const HANDOFF_TTL = 60_000;

const handoffKey = (dir: string): string => `handoff:${dir}`;

/** Open the workspace at `dir` in a new window, showing `destination` there. */
async function openWorkspace(
  context: vscode.ExtensionContext,
  dir: string,
  destination: Destination | undefined,
): Promise<void> {
  if (destination !== undefined) {
    const handoff: Handoff = { destination, at: Date.now() };
    await context.globalState.update(handoffKey(dir), handoff);
  }
  await vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(dir), { forceNewWindow: true });
}

/** On startup, show what a window elsewhere left for this window's workspace. */
async function takeHandoff(context: vscode.ExtensionContext, provider: PageProvider): Promise<void> {
  if (vscode.workspace.workspaceFolders === undefined) {
    return;
  }
  const dir = workspaceFolder().fsPath;
  const handoff = context.globalState.get<Handoff>(handoffKey(dir));
  if (handoff === undefined) {
    return;
  }
  await context.globalState.update(handoffKey(dir), undefined);
  if (Date.now() - handoff.at < HANDOFF_TTL) {
    await provider.show(handoff.destination);
  }
}

/** The file at the cursor on the active file diff. */
function cursorLocation({ path }: FileDiff): Location {
  // Read off whichever side holds the cursor, so only approximate on the before side.
  const line = vscode.window.activeTextEditor?.selection.active.line ?? 0;
  return { kind: "file", path, line };
}

/** The file at the cursor on the active file diff, else the active page. */
function activeDestination(): Destination | undefined {
  const fileDiff = focusedFileDiff();
  if (fileDiff !== undefined) {
    return cursorLocation(fileDiff);
  }
  const editor = activePage();
  return editor === undefined ? undefined : parseRoute(editor.document.uri);
}

async function gotoWorkspace(
  context: vscode.ExtensionContext,
  cabaret: Cabaret,
  provider: PageProvider,
): Promise<void> {
  const change = await activeChange(cabaret, provider);
  if (change === undefined) {
    return;
  }
  const destination = activeDestination();
  const workspace = await workspaceFor(cabaret, change);
  if (workspace === undefined) {
    return;
  }
  if (workspace.kind === "Here") {
    if (destination !== undefined) {
      await provider.show(destination);
    }
  } else {
    await openWorkspace(context, workspace.path, destination);
  }
}

/** Find a change's workspace, offering to create one or check out here if it has none. */
async function workspaceFor(
  cabaret: Cabaret,
  change: ChangeId,
): Promise<{ kind: "Here" } | { kind: "Elsewhere"; path: string } | undefined> {
  const placement = await cabaret.placement(change);
  switch (placement.kind) {
    case "Here":
    case "Elsewhere":
      return placement;
    case "Nowhere": {
      const offer = placement.switchable ? "Check Out Here" : "Create Workspace";
      const detail = placement.switchable
        ? `Check ${change} out in this workspace.`
        : `Create a workspace for ${change} and open it in a new window.`;
      const message = `Cabaret: ${change} is not checked out in any workspace`;
      if ((await vscode.window.showInformationMessage(message, { modal: true, detail }, offer)) === undefined) {
        return undefined;
      }
      if (!placement.switchable) {
        return { kind: "Elsewhere", path: await cabaret.workspaceAdd(change) };
      }
      const switching = (allow: Set<SafeguardKind>) => cabaret.workspaceSwitch(change, allow);
      if ((await despite(`Check ${change} out here`, "Check Out Anyway", switching)) === undefined) {
        return undefined;
      }
      return { kind: "Here" };
    }
  }
}

/** Enter on a file diff opens the file at the cursor's line in the change's workspace. */
async function enterFile(context: vscode.ExtensionContext, cabaret: Cabaret, fileDiff: FileDiff): Promise<void> {
  if (fileDiff.view === "landed") {
    throw new Error(`${fileDiff.path} is shown as ${fileDiff.change} landed it, which no workspace holds`);
  }
  const location = cursorLocation(fileDiff);
  const workspace = await workspaceFor(cabaret, fileDiff.change);
  if (workspace === undefined) {
    return;
  }
  if (workspace.kind === "Here") {
    await openFile(location);
  } else {
    await openWorkspace(context, workspace.path, location);
  }
}

/**
 * `! m` on a file diff: record its files as reviewed up to the tip the diff shows, then move on to
 * the next file in the view as `$` would; after the last, wrap to the view's first file still
 * unreviewed, or back to the view's page once none is. A workspace diff shows nothing committed
 * to review.
 */
async function markFiles(cabaret: Cabaret, provider: PageProvider, filesDiff: FilesDiff): Promise<void> {
  const { view, change, paths, tip } = filesDiff;
  if (view === "workspace") {
    throw new Error(`${words(paths)} is uncommitted in ${change}; commit it to review it`);
  }
  if (view === "landed") {
    throw new Error(`${words(paths)} is shown as ${change} landed it; review the change as it now is`);
  }
  // Found before marking, which takes the files out of the review view.
  const files = await cabaret.viewFiles(change, view);
  const index = files.findLastIndex((file) => paths.includes(file.path));
  if (index === -1) {
    throw new Error(`${words(paths)} is no longer in ${change}'s diff`);
  }
  await cabaret.mark(change, paths, tip);
  vscode.window.showInformationMessage(
    `Cabaret: marked ${words(paths)} of ${change} reviewed up to ${tip.slice(0, 8)}`,
  );
  const unreviewed = new Set((await cabaret.viewFiles(change, "review")).map((file) => file.path));
  const next = files[index + 1] ?? files.find((file) => unreviewed.has(file.path));
  await (next === undefined
    ? provider.open({ kind: "Files", view, change })
    : openFileDiff(cabaret, { view }, change, next));
}

/** `! m` on a diff or review page: record the selected files as reviewed up to the change's tip. */
async function markSelected(cabaret: Cabaret, provider: PageProvider, editor: vscode.TextEditor): Promise<void> {
  const route = parseRoute(editor.document.uri);
  if (route.kind !== "Files" || route.view === "workspace") {
    throw new Error(`the ${pageKind(route)} page lists nothing to review`);
  }
  const page = provider.page(editor.document.uri);
  const files = page === undefined ? [] : selectedFiles(page, editor.selections, { view: route.view });
  if (files.length === 0) {
    throw new Error("no file is selected");
  }
  const paths = files.map((file) => file.path);
  await cabaret.mark(route.change, paths);
  vscode.window.showInformationMessage(`Cabaret: marked ${words(paths)} of ${route.change} reviewed`);
  await provider.refreshOpen();
}

/** Enter over a selection on a view's page: the selected files side by side in a multi-file diff. */
async function diffSelected(cabaret: Cabaret, provider: PageProvider, editor: vscode.TextEditor): Promise<void> {
  const route = parseRoute(editor.document.uri);
  if (route.kind !== "Files" && route.kind !== "LandFiles") {
    throw new Error(`the ${pageKind(route)} page lists no files to diff`);
  }
  const diffed: Diffed = route.kind === "Files" ? { view: route.view } : { view: "landed", land: route.commit };
  const page = provider.page(editor.document.uri);
  const files = page === undefined ? [] : selectedFiles(page, editor.selections, diffed);
  if (files.length === 0) {
    throw new Error("no file is selected");
  }
  await openFileDiffs(cabaret, diffed, route.change, files);
}

/**
 * The changes on the rows selected on the active home page, top down, skipping those shown as
 * context and refusing none; undefined when there is no selection there.
 */
function selectedChanges(provider: PageProvider): ChangeId[] | undefined {
  const editor = activePage();
  if (
    editor === undefined ||
    parseRoute(editor.document.uri).kind !== "Home" ||
    editor.selections.every((selection) => selection.isEmpty)
  ) {
    return undefined;
  }
  const page = provider.page(editor.document.uri);
  if (page === undefined) {
    throw new Error(`${editor.document.uri.toString()} is not rendered`);
  }
  const targets = selectedRows(editor.selections).flatMap((row) => {
    const target = page.lines[row]?.target;
    return target?.kind === "Change" ? [target] : [];
  });
  if (targets.length === 0) {
    throw new Error("no change is selected");
  }
  const changes = targets.filter(({ context }) => !context).map(({ change }) => change);
  if (changes.length === 0) {
    throw new Error("only changes shown as context are selected");
  }
  return [...new Set(changes)];
}

/** What a step of a sequence did, and whether the sequence may go on past it. */
type Step = { report: string; complete: boolean };

/**
 * The step to run on each change of a sequence, the order to go through them when not top down,
 * and what to do once every step completed.
 */
type Plan = { order?: ChangeId[]; step: (change: ChangeId) => Promise<Step>; finish?: () => Promise<void> };

/**
 * Like `action`, but over a selection on the home page `run` goes through the selected changes
 * top down, stopping at the first it cannot complete.
 */
function sequencedAction(
  name: string,
  provider: PageProvider,
  run: (cabaret: Cabaret, change: ChangeId) => Promise<Step>,
): vscode.Disposable {
  return plannedSequence(name, provider, async (cabaret) => ({ step: (change) => run(cabaret, change) }));
}

/**
 * Like `sequencedAction`, but `plan` first sees every change the sequence will go through, and
 * gives the plan to run over them, or nothing when the user backed out.
 */
function plannedSequence(
  name: string,
  provider: PageProvider,
  plan: (cabaret: Cabaret, changes: ChangeId[]) => Promise<Plan | undefined>,
): vscode.Disposable {
  return command(name, async (cabaret) => {
    const selected = selectedChanges(provider);
    const active = selected === undefined ? await activeChange(cabaret, provider) : undefined;
    const changes = selected ?? (active === undefined ? [] : [active]);
    if (changes.length === 0) {
      return;
    }
    const planned = await plan(cabaret, changes);
    if (planned === undefined) {
      return;
    }
    const order = planned.order ?? changes;
    const reports: string[] = [];
    try {
      for (const [index, change] of order.entries()) {
        const { report, complete } = await planned.step(change);
        reports.push(report);
        const skipped = order.slice(index + 1);
        if (!complete) {
          if (skipped.length > 0) {
            reports.push(`stopped before ${words(skipped)}`);
          }
          return;
        }
      }
      await planned.finish?.();
    } finally {
      // A failure partway through still leaves the earlier steps done, so report and show them.
      if (reports.length > 0) {
        vscode.window.showInformationMessage(`Cabaret: ${reports.join("; ")}`);
        await provider.refreshOpen();
      }
    }
  });
}

/** What an action did, and the page its result is on when not the active one. */
type Outcome = string | { report: string; show: Route };

/**
 * `!` then a key: `run` acts on the change the active page is about, found by `subject`, and says
 * what it did, or nothing when the user backed out; the page is then re-rendered to show the
 * result, or the page `run` names is opened instead.
 */
function action(
  name: string,
  provider: PageProvider,
  run: (cabaret: Cabaret, change: ChangeId) => Promise<Outcome | undefined>,
  subject: (cabaret: Cabaret, provider: PageProvider) => Promise<ChangeId | undefined> = activeChange,
): vscode.Disposable {
  return command(name, async (cabaret) => {
    const change = await subject(cabaret, provider);
    if (change === undefined) {
      return;
    }
    const outcome = await run(cabaret, change);
    if (outcome === undefined) {
      return;
    }
    const { report, show } = typeof outcome === "string" ? { report: outcome, show: undefined } : outcome;
    vscode.window.showInformationMessage(`Cabaret: ${report}`);
    await (show === undefined ? provider.refreshOpen() : provider.open(show));
  });
}

const words = (ids: Iterable<string>): string => [...ids].join(", ");

function isRefused(result: unknown): result is Refused {
  return typeof result === "object" && result !== null && "safeguards" in result;
}

/**
 * `attempt`, and whenever safeguards not yet allowed refuse it, asking whether to `action` anyway
 * and retrying with those allowed too; what it did once it goes ahead, undefined once the user
 * declines.
 */
async function despite<Done>(
  action: string,
  proceed: string,
  attempt: (allow: Set<SafeguardKind>) => Promise<Done | Refused>,
): Promise<{ done: Done } | undefined> {
  const allow = new Set<SafeguardKind>();
  for (;;) {
    const result = await attempt(allow);
    if (!isRefused(result)) {
      return { done: result };
    }
    const again = result.safeguards.filter(({ kind }) => allow.has(kind));
    if (again.length > 0) {
      throw new Error(
        `cannot ${action}: refused by safeguards already allowed: ${words(again.map(({ kind }) => kind))}`,
      );
    }
    const choice = await vscode.window.showWarningMessage(
      `${action} anyway?`,
      { modal: true, detail: result.safeguards.map(({ message }) => message).join("\n") },
      proceed,
    );
    if (choice !== proceed) {
      return undefined;
    }
    for (const { kind } of result.safeguards) {
      allow.add(kind);
    }
  }
}

async function rebase(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const rebasing = (allow: Set<SafeguardKind>) => cabaret.rebase(change, undefined, allow);
  const rebased = await despite(`Rebase ${change}`, "Rebase Anyway", rebasing);
  if (rebased === undefined) {
    return { report: `did not rebase ${change}`, complete: false };
  }
  const rebase = rebased.done;
  const report = [
    rebase.merged.size === 0 ? `${change} is already up to date` : `rebased ${change} onto ${words(rebase.merged)}`,
  ];
  if (rebase.conflicts.size > 0) {
    report.push(`conflicts in ${words(rebase.conflicts)}`);
  }
  if (rebase.remaining.size > 0) {
    report.push(`resolve them and rebase again to continue onto ${words(rebase.remaining)}`);
  }
  return { report: report.join("; "), complete: rebase.conflicts.size === 0 && rebase.remaining.size === 0 };
}

function askChangeName(title: string): Thenable<string | undefined> {
  return vscode.window.showInputBox({ title, prompt: "Name of the new change", ignoreFocusOut: true });
}

async function createChild(cabaret: Cabaret, parent: ChangeId): Promise<Outcome | undefined> {
  const name = await askChangeName(`Cabaret: Create Child of ${parent}`);
  if (name === undefined) {
    return undefined;
  }
  const creating = (allow: Set<SafeguardKind>) => cabaret.create(name, parent, allow);
  const created = await despite(`Create ${name}`, "Create Anyway", creating);
  if (created === undefined) {
    return undefined;
  }
  const change = created.done;
  return { report: `created ${change} with parent ${parent}`, show: { kind: "Show", change } };
}

async function createParent(cabaret: Cabaret, child: ChangeId): Promise<Outcome | undefined> {
  const name = await askChangeName(`Cabaret: Create Parent of ${child}`);
  if (name === undefined) {
    return undefined;
  }
  const parent = await cabaret.createParent(name, child);
  return { report: `created ${parent} as parent of ${child}`, show: { kind: "Show", change: parent } };
}

async function addOwner(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const owner = await vscode.window.showInputBox({
    title: `Cabaret: Add Owner of ${change}`,
    prompt: "Email of the new owner",
    ignoreFocusOut: true,
  });
  if (owner === undefined) {
    return undefined;
  }
  await cabaret.addOwner(change, owner);
  return `added ${owner} as an owner of ${change}`;
}

async function removeOwner(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const { owners } = await cabaret.change(change);
  const owner = await vscode.window.showQuickPick([...owners], { title: `Cabaret: Remove Owner of ${change}` });
  if (owner === undefined) {
    return undefined;
  }
  const removing = (allow: Set<SafeguardKind>) => cabaret.removeOwner(change, owner, allow);
  if ((await despite(`Remove ${owner} as an owner of ${change}`, "Remove Anyway", removing)) === undefined) {
    return undefined;
  }
  return `removed ${owner} as an owner of ${change}`;
}

async function addParent(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const parent = await pickChange(cabaret, `Cabaret: Add Parent of ${change}`);
  if (parent === undefined) {
    return undefined;
  }
  const attempt = (allow: Set<SafeguardKind>) => cabaret.addParent(change, parent, allow);
  if ((await despite(`Add ${parent} as a parent of ${change}`, "Add Anyway", attempt)) === undefined) {
    return undefined;
  }
  return `added ${parent} as a parent of ${change}`;
}

async function removeParent(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const items = await changeItems(cabaret, (await cabaret.change(change)).parents);
  const parent = (
    await vscode.window.showQuickPick(items, {
      title: `Cabaret: Remove Parent of ${change}`,
      placeHolder: items.length === 0 ? `${change} declares no parents` : undefined,
    })
  )?.change;
  if (parent === undefined) {
    return undefined;
  }
  const attempt = (allow: Set<SafeguardKind>) => cabaret.removeParent(change, parent, allow);
  if ((await despite(`Remove ${parent} as a parent of ${change}`, "Remove Anyway", attempt)) === undefined) {
    return undefined;
  }
  return `removed ${parent} as a parent of ${change}`;
}

async function fixParents(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const attempt = (allow: Set<SafeguardKind>) => cabaret.fixParents(change, allow);
  if ((await despite(`Fix parents of ${change}`, "Fix Anyway", attempt)) === undefined) {
    return undefined;
  }
  return `parents of ${change} are now ${words((await cabaret.change(change)).parents)}`;
}

/** The change among `changes` checked out in this window's workspace, if any. */
async function changeHere(cabaret: Cabaret, changes: Iterable<ChangeId>): Promise<ChangeId | undefined> {
  for (const change of changes) {
    if ((await cabaret.placement(change)).kind === "Here") {
      return change;
    }
  }
  return undefined;
}

/**
 * Once the user confirms, close every editor so unsaved files are dealt with before anything is
 * deleted.
 */
async function releaseHere(change: ChangeId): Promise<boolean> {
  const confirm = "Delete and Close Folder";
  const choice = await vscode.window.showWarningMessage(
    `Delete the workspace holding ${change}, which is open in this window?`,
    { modal: true, detail: "Every editor closes first, then this window's folder once the workspace is deleted." },
    confirm,
  );
  if (choice !== confirm) {
    return false;
  }
  await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  if (vscode.workspace.textDocuments.some((document) => document.isDirty)) {
    throw new Error(`kept the workspace holding ${change}, as closing its unsaved files was cancelled`);
  }
  return true;
}

/**
 * Delete this window's workspace, which is left for last as the window's `Cabaret` is opened in it.
 * Closing the folder restarts the extension host, so nothing may follow it.
 */
async function deleteHereAndCloseFolder(cabaret: Cabaret, change: ChangeId): Promise<void> {
  if (await deleteWorkspace(cabaret, change)) {
    await vscode.commands.executeCommand("workbench.action.closeFolder");
  }
}

/** Delete the workspace holding `change`, asking should safeguards refuse it; false when the user declines. */
async function deleteWorkspace(cabaret: Cabaret, change: ChangeId): Promise<boolean> {
  const deleting = (allow: Set<SafeguardKind>) => cabaret.workspaceRemove(change, allow);
  return (await despite(`Delete the workspace holding ${change}`, "Delete Anyway", deleting)) !== undefined;
}

/**
 * Land once the user confirms, since landing cannot be undone. Safeguards get a second
 * confirmation of their own, so a habitual Enter on the routine one cannot bypass them. Landing
 * archives a change that is not permanent, leaving its dedicated workspace nothing to do, so
 * deleting those workspaces is the default. Shared workspaces, like main, go on to other changes.
 */
async function planLand(cabaret: Cabaret, changes: ChangeId[]): Promise<Plan | undefined> {
  const doomed = new Map<ChangeId, WorkspaceId>();
  for (const change of changes) {
    const [{ permanent }, placement] = await Promise.all([cabaret.change(change), cabaret.placement(change)]);
    if (!permanent && placement.kind !== "Nowhere" && placement.dedicated) {
      doomed.set(change, placement.workspace);
    }
  }
  const noun = doomed.size === 1 ? "Workspace" : "Workspaces";
  const landAndDelete = `Land and Delete ${noun}`;
  const landOnly = doomed.size === 0 ? "Land" : `Land and Keep ${noun}`;
  const irreversible =
    doomed.size === 0
      ? "This cannot be undone."
      : `This cannot be undone. These workspaces will have nothing left to do: ${words(doomed.values())}.`;
  const choice = await vscode.window.showWarningMessage(
    `Land ${words(changes)}?`,
    { modal: true, detail: irreversible },
    ...(doomed.size === 0 ? [landOnly] : [landAndDelete, landOnly]),
  );
  if (choice === undefined) {
    return undefined;
  }
  const deleting = choice === landAndDelete;
  const here = deleting ? await changeHere(cabaret, doomed.keys()) : undefined;
  if (here !== undefined && !(await releaseHere(here))) {
    return undefined;
  }
  return {
    step: async (change) => {
      const landing = (allow: Set<SafeguardKind>) => cabaret.land(change, allow);
      const land = await despite(`Land ${change}`, "Land Anyway", landing);
      if (land === undefined) {
        return { report: `did not land ${change}`, complete: false };
      }
      const landed = `landed ${change} into ${land.done}`;
      const workspace = doomed.get(change);
      if (!deleting || workspace === undefined || change === here) {
        return { report: landed, complete: true };
      }
      if (!(await deleteWorkspace(cabaret, change))) {
        return { report: `${landed}; kept workspace ${workspace}`, complete: true };
      }
      return { report: `${landed}; deleted workspace ${workspace}`, complete: true };
    },
    finish: here === undefined ? undefined : () => deleteHereAndCloseFolder(cabaret, here),
  };
}

async function planDeleteWorkspaces(cabaret: Cabaret, changes: ChangeId[]): Promise<Plan | undefined> {
  const here = await changeHere(cabaret, changes);
  if (here !== undefined && !(await releaseHere(here))) {
    return undefined;
  }
  return {
    step: async (change) => {
      if (change === here) {
        return { report: `left the workspace holding ${change}, open in this window, for last`, complete: true };
      }
      if (!(await deleteWorkspace(cabaret, change))) {
        return { report: `did not delete the workspace holding ${change}`, complete: false };
      }
      return { report: `deleted the workspace holding ${change}`, complete: true };
    },
    finish: here === undefined ? undefined : () => deleteHereAndCloseFolder(cabaret, here),
  };
}

async function toggleArchived(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const { archived } = await cabaret.change(change);
  const [verb, done] = archived ? ["Unarchive", "unarchived"] : ["Archive", "archived"];
  const toggling = (allow: Set<SafeguardKind>) =>
    archived ? cabaret.unarchive(change, allow) : cabaret.archive(change, allow);
  if ((await despite(`${verb} ${change}`, `${verb} Anyway`, toggling)) === undefined) {
    return { report: `did not ${verb.toLowerCase()} ${change}`, complete: false };
  }
  return { report: `${done} ${change}`, complete: true };
}

/** Endorse the change, asking before endorsing despite safeguards, or withdraw an endorsement. */
async function toggleEndorsed(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const [{ endorsers }, you] = await Promise.all([cabaret.change(change), cabaret.identity()]);
  if (endorsers.has(you)) {
    await cabaret.unendorse(change);
    return { report: `withdrew endorsement of ${change}`, complete: true };
  }
  const endorsing = (allow: Set<SafeguardKind>) => cabaret.endorse(change, allow);
  if ((await despite(`Endorse ${change}`, "Endorse Anyway", endorsing)) === undefined) {
    return { report: `did not endorse ${change}`, complete: false };
  }
  return { report: `endorsed ${change}`, complete: true };
}

/** Put the change up for review by the next wider audience, asking before going despite safeguards. */
async function widenReviewing(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const widening = (allow: Set<SafeguardKind>) => cabaret.widenReviewing(change, allow);
  const widened = await despite(`Widen review of ${change}`, "Widen Anyway", widening);
  if (widened === undefined) {
    return { report: `did not widen review of ${change}`, complete: false };
  }
  return { report: `${change} reviewing: ${widened.done}`, complete: true };
}

/**
 * Toggle whether each change is archived. Archiving leaves a change's dedicated workspace nothing
 * to do, so the user is first offered deleting those workspaces, as when landing. Children are
 * drawn below their parents, so unarchiving goes top down and archiving bottom up, sparing the
 * safeguards against archived parents and open children within the selection.
 */
async function planToggleArchived(cabaret: Cabaret, changes: ChangeId[]): Promise<Plan | undefined> {
  const unarchiving: ChangeId[] = [];
  const archiving: ChangeId[] = [];
  const doomed = new Map<ChangeId, WorkspaceId>();
  for (const change of changes) {
    const [{ archived }, placement] = await Promise.all([cabaret.change(change), cabaret.placement(change)]);
    (archived ? unarchiving : archiving).push(change);
    if (!archived && placement.kind !== "Nowhere" && placement.dedicated) {
      doomed.set(change, placement.workspace);
    }
  }
  let deleting = false;
  if (doomed.size > 0) {
    const noun = doomed.size === 1 ? "Workspace" : "Workspaces";
    const archiveAndDelete = `Archive and Delete ${noun}`;
    const choice = await vscode.window.showWarningMessage(
      `Archive ${words(doomed.keys())}?`,
      { modal: true, detail: `These workspaces will have nothing left to do: ${words(doomed.values())}.` },
      archiveAndDelete,
      `Archive and Keep ${noun}`,
    );
    if (choice === undefined) {
      return undefined;
    }
    deleting = choice === archiveAndDelete;
  }
  const here = deleting ? await changeHere(cabaret, doomed.keys()) : undefined;
  if (here !== undefined && !(await releaseHere(here))) {
    return undefined;
  }
  return {
    order: [...unarchiving, ...archiving.reverse()],
    step: async (change) => {
      const toggled = await toggleArchived(cabaret, change);
      const workspace = doomed.get(change);
      if (!toggled.complete || !deleting || workspace === undefined || change === here) {
        return toggled;
      }
      if (!(await deleteWorkspace(cabaret, change))) {
        return { report: `${toggled.report}; kept workspace ${workspace}`, complete: true };
      }
      return { report: `${toggled.report}; deleted workspace ${workspace}`, complete: true };
    },
    finish: here === undefined ? undefined : () => deleteHereAndCloseFolder(cabaret, here),
  };
}

/** Commit `files` of `change`, all when empty, asking before committing despite safeguards. */
async function commit(cabaret: Cabaret, change: ChangeId, files: ChangedFile[]): Promise<boolean> {
  const committing = (allow: Set<SafeguardKind>) => cabaret.commit(change, files, allow);
  return (await despite(`Commit to ${change}`, "Commit Anyway", committing)) !== undefined;
}

async function commitAll(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  return (await commit(cabaret, change, [])) ? `committed all files to ${change}` : undefined;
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

/** The files `diffed` on the selected rows. */
function selectedFiles(page: Page, selections: readonly vscode.Selection[], diffed: Diffed): ChangedFile[] {
  const files = selectedRows(selections).flatMap((row) => {
    const target = page.lines[row]?.target;
    const of: Diffed | undefined =
      target?.kind === "Diff"
        ? { view: target.view }
        : target?.kind === "LandDiff"
          ? { view: "landed", land: target.commit }
          : undefined;
    return (target?.kind === "Diff" || target?.kind === "LandDiff") && of !== undefined && sameDiffed(of, diffed)
      ? target.files
      : [];
  });
  // A folder's row repeats the files on the rows under it.
  return [...new Map(files.map((file) => [file.path, file])).values()];
}

/** The uncommitted files selected on the active page, refusing none. */
function selectedWorkspaceFiles(provider: PageProvider): ChangedFile[] {
  const editor = activePage();
  const page = editor === undefined ? undefined : provider.page(editor.document.uri);
  const files =
    editor === undefined || page === undefined ? [] : selectedFiles(page, editor.selections, { view: "workspace" });
  if (files.length === 0) {
    throw new Error("no file is selected");
  }
  return files;
}

async function commitSelected(cabaret: Cabaret, provider: PageProvider, change: ChangeId): Promise<string | undefined> {
  const files = selectedWorkspaceFiles(provider);
  if (!(await commit(cabaret, change, files))) {
    return undefined;
  }
  return `committed ${words(files.map((file) => file.path))} to ${change}`;
}

async function discardSelected(
  cabaret: Cabaret,
  provider: PageProvider,
  change: ChangeId,
): Promise<string | undefined> {
  const files = selectedWorkspaceFiles(provider);
  const paths = words(files.map((file) => file.path));
  const discard = await vscode.window.showWarningMessage(
    `Discard the uncommitted changes to ${paths} in ${change}?`,
    { modal: true, detail: "They are not recorded anywhere, so this cannot be undone." },
    "Discard",
  );
  if (discard === undefined) {
    return undefined;
  }
  await cabaret.discard(change, files);
  return `discarded ${paths} from ${change}`;
}

export function activate(context: vscode.ExtensionContext) {
  const provider = new PageProvider();
  for (const document of vscode.workspace.textDocuments) {
    void inPageLanguage(document);
  }
  context.subscriptions.push(
    provider,
    vscode.workspace.registerTextDocumentContentProvider(SCHEME, provider),
    vscode.languages.registerDocumentLinkProvider({ scheme: SCHEME }, provider),
    vscode.languages.registerFoldingRangeProvider({ scheme: SCHEME }, provider),
    vscode.workspace.registerTextDocumentContentProvider(BLOB_SCHEME, new BlobProvider()),
    vscode.workspace.registerFileSystemProvider(DESCRIPTION_SCHEME, new DescriptionProvider(), {
      isCaseSensitive: true,
    }),
    // Pages restored with the window or opened by a link skip `open`.
    vscode.workspace.onDidOpenTextDocument(inPageLanguage),
    vscode.window.onDidChangeVisibleTextEditors((editors) => {
      for (const editor of editors) {
        provider.decorate(editor);
      }
      void reporting(() => provider.refreshArrivals(editors));
    }),
    // Coming back to the window, as from a terminal, is when changes made outside it show up.
    vscode.window.onDidChangeWindowState(({ focused }) => {
      if (focused) {
        void reporting(() => provider.refreshOpen());
      }
    }),
    // Saving a file changes what the workspace page shows, saving a description the show page.
    vscode.workspace.onDidSaveTextDocument(() => reporting(() => provider.refreshOpen())),
    vscode.window.onDidChangeTextEditorSelection(({ textEditor }) => {
      if (textEditor.document.uri.scheme === SCHEME) {
        provider.rememberSelection(textEditor);
      }
    }),
    // A re-rendered page needs its new lines painted too.
    vscode.workspace.onDidChangeTextDocument(({ document }) => {
      if (document.uri.scheme === SCHEME) {
        for (const editor of vscode.window.visibleTextEditors) {
          if (editor.document === document) {
            provider.decorate(editor);
          }
        }
      }
    }),
    // A switch updates the active editor and the tab model separately, so recompute on either.
    vscode.window.onDidChangeActiveTextEditor(updatePageContext),
    vscode.window.tabGroups.onDidChangeTabs(updatePageContext),
    vscode.commands.registerCommand("cabaret.openPage", (uri: string) =>
      reporting(() => provider.open(parseRoute(vscode.Uri.parse(uri)))),
    ),
    command("cabaret.home", () => provider.open(HOME)),
    onChange("cabaret.showChange", provider, (_, change) => provider.open({ kind: "Show", change })),
    command("cabaret.diff", (cabaret) => switchView(cabaret, provider, "diff")),
    command("cabaret.review", (cabaret) => switchView(cabaret, provider, "review")),
    onChange("cabaret.workspaceDiff", provider, (_, change) =>
      provider.open({ kind: "Files", view: "workspace", change }),
    ),
    onChange("cabaret.editTitle", provider, (cabaret, change) => editTitle(cabaret, provider, change)),
    onChange("cabaret.editDescription", provider, (_, change) => editDescription(change)),
    // Enter: follow whatever the cursor is on, or diff the files selected on a view's page all at
    // once; on a file diff, into the file itself.
    command("cabaret.stepIn", async (cabaret) => {
      const fileDiff = focusedFileDiff();
      if (fileDiff !== undefined) {
        await enterFile(context, cabaret, fileDiff);
        return;
      }
      const editor = activePage();
      if (editor !== undefined && editor.selections.some((selection) => !selection.isEmpty)) {
        await diffSelected(cabaret, provider, editor);
        return;
      }
      const target = editor === undefined ? undefined : provider.targetUnderCursor(editor);
      if (target !== undefined) {
        await follow(cabaret, provider, target);
      }
    }),
    // Escape: out one scope, a file diff into the view it came from.
    command("cabaret.stepOut", async () => {
      const filesDiff = activeFilesDiff();
      if (filesDiff !== undefined) {
        await provider.open(filesRoute(filesDiff, filesDiff.change));
        return;
      }
      const editor = activePage();
      const out = editor === undefined ? undefined : enclosing(parseRoute(editor.document.uri));
      if (out !== undefined) {
        await provider.open(out);
      }
    }),
    command("cabaret.refresh", () => provider.refreshOpen()),
    // `! m`: mark reviewed what is on screen, a file diff or the files selected on a page. The
    // title bar button passes its diff, whose group a click leaves unfocused.
    vscode.commands.registerCommand("cabaret.mark", (clicked?: vscode.Uri) =>
      reporting(async () => {
        const cabaret = openCabaret();
        const active = tabFileDiffs(vscode.window.tabGroups.activeTabGroup.activeTab);
        if (clicked !== undefined && !active.some(({ sides }) => sides.modified.toString() === clicked.toString())) {
          throw new Error("focus the diff to mark it");
        }
        const filesDiff = activeFilesDiff();
        if (filesDiff !== undefined) {
          await markFiles(cabaret, provider, filesDiff);
          return;
        }
        const editor = activePage();
        if (editor !== undefined) {
          await markSelected(cabaret, provider, editor);
        }
      }),
    ),
    command("cabaret.stepUp", (cabaret) => step(cabaret, provider, "up")),
    command("cabaret.stepDown", (cabaret) => step(cabaret, provider, "down")),
    action("cabaret.createChild", provider, createChild, parentForNewChange),
    action("cabaret.createParent", provider, createParent),
    action("cabaret.addOwner", provider, addOwner),
    action("cabaret.removeOwner", provider, removeOwner),
    action("cabaret.addParent", provider, addParent),
    action("cabaret.removeParent", provider, removeParent),
    action("cabaret.fixParents", provider, fixParents),
    plannedSequence("cabaret.land", provider, planLand),
    sequencedAction("cabaret.rebase", provider, rebase),
    plannedSequence("cabaret.toggleArchived", provider, planToggleArchived),
    sequencedAction("cabaret.toggleEndorsed", provider, toggleEndorsed),
    sequencedAction("cabaret.widenReviewing", provider, widenReviewing),
    action("cabaret.commitAll", provider, commitAll),
    action("cabaret.commitSelected", provider, (cabaret, change) => commitSelected(cabaret, provider, change)),
    action("cabaret.discardSelected", provider, (cabaret, change) => discardSelected(cabaret, provider, change)),
    sequencedAction("cabaret.createWorkspace", provider, async (cabaret, change) => ({
      report: `created a workspace for ${change} at ${await cabaret.workspaceAdd(change)}`,
      complete: true,
    })),
    plannedSequence("cabaret.deleteWorkspace", provider, planDeleteWorkspaces),
    command("cabaret.gotoWorkspace", (cabaret) => gotoWorkspace(context, cabaret, provider)),
  );
  updatePageContext();
  // Leaderkey scans `leaderkey.overrides.*` contributions when it activates, which can precede
  // this extension registering its own; a rescan picks the bindings up either way.
  if (vscode.extensions.getExtension("JimmyZJX.leaderkey") !== undefined) {
    void vscode.commands.executeCommand("leaderkey.refreshConfigs").then(undefined, () => undefined);
  }
  void reporting(() => provider.revive());
  void reporting(() => takeHandoff(context, provider));
}
