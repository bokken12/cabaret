import { type PlacedCr, type RepoPath } from "@cabaret/node";
import * as vscode from "vscode";

import { type CrStyle, crStyle, Inheritance } from "./crStyles.js";
import { BLOB_SCHEME, blobFileDiff } from "./fileDiffs.js";
import { type ChangeAt } from "./routes.js";
import { openCabaret, reporting, workspaceFolder } from "./session.js";

const ACCENT = new vscode.ThemeColor("cabaret.accentForeground");

const STYLES: Record<CrStyle, vscode.DecorationRenderOptions> = {
  yours: {
    color: ACCENT,
    fontWeight: "bold",
    overviewRulerColor: ACCENT,
    overviewRulerLane: vscode.OverviewRulerLane.Right,
  },
  others: { color: ACCENT },
  later: { color: new vscode.ThemeColor("descriptionForeground") },
  inherited: { opacity: "0.5" },
};

const CR_STYLES = Object.keys(STYLES) as CrStyle[];

/** The file an editor shows: in this workspace, or on a side of a diff of `at`. */
type Shown = { path: RepoPath; at?: ChangeAt };

function shown({ uri }: vscode.TextDocument): Shown | undefined {
  if (uri.scheme === BLOB_SCHEME) {
    const { change, land } = blobFileDiff(uri);
    return { path: uri.path.slice(1), at: { change, land } };
  }
  const root = `${workspaceFolder().path}/`;
  return uri.scheme === "file" && uri.path.startsWith(root) ? { path: uri.path.slice(root.length) } : undefined;
}

/** Paints the `CR`s in the files editors show, over whatever highlighting their languages have. */
export class CrHighlights implements vscode.Disposable {
  private readonly decorations = Object.fromEntries(
    CR_STYLES.map((style) => [style, vscode.window.createTextEditorDecorationType(STYLES[style])]),
  ) as Record<CrStyle, vscode.TextEditorDecorationType>;
  private readonly listeners: vscode.Disposable;
  /** Those the change adds, by path; undefined until first looked for, as when not on a repository. */
  private added: Map<RepoPath, PlacedCr[]> | undefined;
  private readonly inheritance = new WeakMap<vscode.TextDocument, Inheritance>();
  /** The documents edited since they were painted, and when each is to be. */
  private readonly edited = new Map<vscode.TextDocument, NodeJS.Timeout>();

  constructor(onDidFind: vscode.Event<PlacedCr[]>) {
    this.listeners = vscode.Disposable.from(
      onDidFind((crs) => {
        this.added = Map.groupBy(crs, ({ path }) => path);
        this.paint(vscode.window.visibleTextEditors);
      }),
      vscode.window.onDidChangeVisibleTextEditors((editors) => this.paint(editors)),
      vscode.workspace.onDidChangeTextDocument(({ document }) => this.repaintSoon(document)),
      vscode.workspace.onDidCloseTextDocument((document) => this.forget(document)),
    );
  }

  dispose(): void {
    this.listeners.dispose();
    for (const document of this.edited.keys()) {
      this.forget(document);
    }
    for (const decoration of Object.values(this.decorations)) {
      decoration.dispose();
    }
  }

  private forget(document: vscode.TextDocument): void {
    clearTimeout(this.edited.get(document));
    this.edited.delete(document);
  }

  /** Paint `document` once typing in it pauses; until then what is painted moves with the text. */
  private repaintSoon(document: vscode.TextDocument): void {
    this.forget(document);
    const repaint = () => {
      this.forget(document);
      this.paint(vscode.window.visibleTextEditors.filter((editor) => editor.document === document));
    };
    this.edited.set(document, setTimeout(repaint, 100));
  }

  private paint(editors: readonly vscode.TextEditor[]): void {
    const { added } = this;
    if (added === undefined) {
      return;
    }
    for (const editor of editors) {
      const file = shown(editor.document);
      if (file !== undefined) {
        void reporting(() => this.paintEditor(editor, file, added));
      }
    }
  }

  private async paintEditor(
    editor: vscode.TextEditor,
    { path, at }: Shown,
    added: Map<RepoPath, PlacedCr[]>,
  ): Promise<void> {
    const { document } = editor;
    const { version, isDirty } = document;
    const crs = await openCabaret().textCrs(path, document.getText(), at?.change, at?.land);
    // Edited or searched again since, so to be painted again.
    if (document.version !== version || document.isDirty !== isDirty || this.added !== added) {
      return;
    }
    // Which lines of a diff the change adds, the diff itself shows.
    const inheritance = at === undefined ? this.inheritanceOf(document) : undefined;
    if (!isDirty) {
      inheritance?.save(crs, new Set(added.get(path)?.map(({ line }) => line)));
    }
    const styled = Map.groupBy(crs, (cr) => crStyle(cr, inheritance?.has(cr, !isDirty) ?? false));
    for (const style of CR_STYLES) {
      const ranges = styled.get(style)?.map(({ line, start, end }) => new vscode.Range(line, start, line, end));
      editor.setDecorations(this.decorations[style], ranges ?? []);
    }
  }

  private inheritanceOf(document: vscode.TextDocument): Inheritance {
    const inheritance = this.inheritance.get(document) ?? new Inheritance();
    this.inheritance.set(document, inheritance);
    return inheritance;
  }
}
