import { type ChangeId } from "@cabaret/node";
import * as vscode from "vscode";

import {
  addOwner,
  addParent,
  createChild,
  createParent,
  fixParents,
  planDeleteWorkspaces,
  planLand,
  planToggleArchived,
  rebase,
  removeOwner,
  removeParent,
  toggleEndorsed,
  widenReviewing,
} from "./actions.js";
import { commitAll, commitSelected, discardSelected } from "./commits.js";
import { CrHighlights } from "./crHighlights.js";
import { CrProblems } from "./crs.js";
import { DESCRIPTION_SCHEME, DescriptionProvider, editDescription, editTitle } from "./descriptions.js";
import { BLOB_SCHEME, BlobProvider } from "./fileDiffs.js";
import { mark, step, stepIn, stepOut, switchView } from "./navigate.js";
import { updatePageContext } from "./pageContext.js";
import { registerPerspective } from "./perspective.js";
import { onChange, parentForNewChange } from "./pickChange.js";
import { syncPeriodically, watchRepository } from "./repository.js";
import { HOME, type Location, parseRoute, SCHEME } from "./routes.js";
import { action, plannedSequence, sequencedAction } from "./sequence.js";
import { type Pages, PreferredPages } from "./pages.js";
import { command, reporting, viewedCabaret } from "./session.js";
import { inPageLanguage, TextPages } from "./textPages.js";
import { WebPages } from "./webPages.js";
import { gotoWorkspace, openInWorkspace, takeHandoff } from "./workspaces.js";

export function activate(context: vscode.ExtensionContext) {
  let watching: vscode.Disposable | undefined;
  const rendering = () => {
    // From the first page rendered, as a window not on a repository has none to watch or sync with.
    watching ??= vscode.Disposable.from(
      watchRepository(() => pages.refreshOpen()),
      syncPeriodically(),
    );
  };
  const text = new TextPages(rendering);
  const html = new WebPages(context.extensionUri, rendering);
  const pages: Pages = new PreferredPages({ html, text });
  const problems = new CrProblems();
  const highlights = new CrHighlights(problems.onDidFind);
  for (const document of vscode.workspace.textDocuments) {
    void inPageLanguage(document);
  }
  context.subscriptions.push(
    text,
    problems,
    highlights,
    html.register(),
    new vscode.Disposable(() => watching?.dispose()),
    vscode.workspace.registerTextDocumentContentProvider(SCHEME, text),
    vscode.languages.registerDocumentLinkProvider({ scheme: SCHEME }, text),
    vscode.languages.registerFoldingRangeProvider({ scheme: SCHEME }, text),
    vscode.workspace.registerTextDocumentContentProvider(BLOB_SCHEME, new BlobProvider()),
    vscode.workspace.registerFileSystemProvider(DESCRIPTION_SCHEME, new DescriptionProvider(), {
      isCaseSensitive: true,
    }),
    // Pages restored with the window or opened by a link skip `open`.
    vscode.workspace.onDidOpenTextDocument(inPageLanguage),
    vscode.window.onDidChangeVisibleTextEditors((editors) => {
      for (const editor of editors) {
        text.decorate(editor);
      }
      void reporting(() => text.refreshArrivals(editors));
    }),
    // Coming back to the window, as from a terminal, is when changes made outside it show up.
    vscode.window.onDidChangeWindowState(({ focused }) => {
      if (focused) {
        void reporting(() => pages.refreshOpen());
        void problems.refresh();
      }
    }),
    // Saving a file changes what the workspace page shows, saving a description the show page.
    vscode.workspace.onDidSaveTextDocument(() => {
      void reporting(() => pages.refreshOpen());
      void problems.refresh();
    }),
    vscode.window.onDidChangeTextEditorSelection(({ textEditor }) => {
      if (textEditor.document.uri.scheme === SCHEME) {
        text.rememberSelection(textEditor);
      }
    }),
    // A re-rendered page needs its new lines painted too.
    vscode.workspace.onDidChangeTextDocument(({ document }) => {
      if (document.uri.scheme === SCHEME) {
        for (const editor of vscode.window.visibleTextEditors) {
          if (editor.document === document) {
            text.decorate(editor);
          }
        }
      }
    }),
    // A switch updates the active editor and the tab model separately, so recompute on either.
    vscode.window.onDidChangeActiveTextEditor(() => updatePageContext(pages)),
    vscode.window.tabGroups.onDidChangeTabs(() => updatePageContext(pages)),
    vscode.commands.registerCommand("cabaret.openPage", (uri: string) =>
      reporting(() => pages.open(parseRoute(vscode.Uri.parse(uri)))),
    ),
    vscode.commands.registerCommand("cabaret.openLine", (change: ChangeId, location: Location) =>
      reporting(() => openInWorkspace(context, viewedCabaret(), change, location)),
    ),
    registerPerspective(pages),
    command("cabaret.home", () => pages.open(HOME)),
    onChange("cabaret.showChange", pages, (_, change) => pages.open({ kind: "Show", change })),
    command("cabaret.diff", (cabaret) => switchView(cabaret, pages, "diff")),
    command("cabaret.review", (cabaret) => switchView(cabaret, pages, "review")),
    onChange("cabaret.workspaceDiff", pages, (_, change) => pages.open({ kind: "Files", view: "workspace", change })),
    command("cabaret.showCrs", () => problems.show()),
    onChange("cabaret.editTitle", pages, (cabaret, change) => editTitle(cabaret, pages, change)),
    onChange("cabaret.editDescription", pages, (_, change) => editDescription(change)),
    command("cabaret.stepIn", (cabaret) => stepIn(context, cabaret, pages)),
    command("cabaret.stepOut", () => stepOut(pages)),
    command("cabaret.refresh", () => pages.refreshOpen()),
    vscode.commands.registerCommand("cabaret.mark", (clicked?: unknown) =>
      // A page's context menu passes what was clicked too, but its cursor is already there.
      reporting(() => mark(viewedCabaret(), pages, clicked instanceof vscode.Uri ? clicked : undefined)),
    ),
    command("cabaret.stepUp", (cabaret) => step(cabaret, pages, "up")),
    command("cabaret.stepDown", (cabaret) => step(cabaret, pages, "down")),
    action("cabaret.createChange", pages, createChild, (cabaret) => cabaret.trunk()),
    action("cabaret.createChild", pages, createChild, parentForNewChange),
    action("cabaret.createParent", pages, createParent),
    action("cabaret.addOwner", pages, addOwner),
    action("cabaret.removeOwner", pages, removeOwner),
    action("cabaret.addParent", pages, addParent),
    action("cabaret.removeParent", pages, removeParent),
    action("cabaret.fixParents", pages, fixParents),
    plannedSequence("cabaret.land", pages, planLand),
    sequencedAction("cabaret.rebase", pages, rebase),
    plannedSequence("cabaret.toggleArchived", pages, planToggleArchived),
    sequencedAction("cabaret.toggleEndorsed", pages, toggleEndorsed),
    sequencedAction("cabaret.widenReviewing", pages, widenReviewing),
    action("cabaret.commitAll", pages, commitAll),
    action("cabaret.commitSelected", pages, (cabaret, change) => commitSelected(cabaret, pages, change)),
    action("cabaret.discardSelected", pages, (cabaret, change) => discardSelected(cabaret, pages, change)),
    sequencedAction("cabaret.createWorkspace", pages, async (cabaret, change) => ({
      report: `created a workspace for ${await cabaret.called(change)} at ${await cabaret.workspaceAdd(change)}`,
      complete: true,
    })),
    plannedSequence("cabaret.deleteWorkspace", pages, planDeleteWorkspaces),
    command("cabaret.gotoWorkspace", (cabaret) => gotoWorkspace(context, cabaret, pages)),
  );
  updatePageContext(pages);
  // Leaderkey scans `leaderkey.overrides.*` contributions when it activates, which can precede
  // this extension registering its own; a rescan picks the bindings up either way.
  if (vscode.extensions.getExtension("JimmyZJX.leaderkey") !== undefined) {
    void vscode.commands.executeCommand("leaderkey.refreshConfigs").then(undefined, () => undefined);
  }
  void reporting(() => text.revive());
  problems.start();
  void reporting(() => takeHandoff(context, pages));
}
