import { type ChangeId, type Route } from "@cabaret/node";
import * as vscode from "vscode";

import {
  addOwner,
  addParent,
  createChild,
  createParent,
  planDeleteWorkspaces,
  planLand,
  planToggleArchived,
  removeOwner,
  removeParent,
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
import { HOME, type Location } from "./routes.js";
import { action, doEach, sequence } from "./sequence.js";
import { Pages } from "./pages.js";
import { command, perform, reporting, viewedCabaret } from "./session.js";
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
  const pages: Pages = new Pages(context.extensionUri, rendering);
  const problems = new CrProblems();
  const highlights = new CrHighlights(problems.onDidFind);
  context.subscriptions.push(
    problems,
    highlights,
    pages.register(),
    new vscode.Disposable(() => watching?.dispose()),
    vscode.workspace.registerTextDocumentContentProvider(BLOB_SCHEME, new BlobProvider()),
    vscode.workspace.registerFileSystemProvider(DESCRIPTION_SCHEME, new DescriptionProvider(), {
      isCaseSensitive: true,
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
    // A switch updates the active editor and the tab model separately, so recompute on either.
    vscode.window.onDidChangeActiveTextEditor(() => updatePageContext()),
    vscode.window.tabGroups.onDidChangeTabs(() => updatePageContext()),
    vscode.commands.registerCommand("cabaret.openPage", (route: Route) => reporting(() => pages.open(route))),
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
    action("cabaret.editTitle", pages, editTitle),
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
<<<<<<< opossum-scouring-qzs15fwm
    action("cabaret.fixParents", pages, (cabaret, change) => perform(cabaret, change, { kind: "FixParents" })),
    sequence("cabaret.land", pages, planLand),
    sequence("cabaret.rebase", pages, (cabaret) => doEach(cabaret, "rebase")),
    sequence("cabaret.toggleArchived", pages, planToggleArchived),
    sequence("cabaret.toggleEndorsed", pages, (cabaret) => doEach(cabaret, "toggle-endorsed")),
    sequence("cabaret.widenReviewing", pages, (cabaret) => doEach(cabaret, "widen-reviewing")),
||||||| base
    action("cabaret.fixParents", pages, (cabaret, change) => perform(cabaret, change, { kind: "FixParents" })),
    plannedSequence("cabaret.land", pages, planLand),
    sequencedAction("cabaret.rebase", pages, (cabaret, change) => perform(cabaret, change, { kind: "Rebase" })),
    plannedSequence("cabaret.toggleArchived", pages, planToggleArchived),
    sequencedAction("cabaret.toggleEndorsed", pages, toggleEndorsed),
    sequencedAction("cabaret.widenReviewing", pages, widenReviewing),
=======
    action("cabaret.fixParents", pages, (cabaret, change) => perform(cabaret, { kind: "FixParents", change })),
    plannedSequence("cabaret.land", pages, planLand),
    sequencedAction("cabaret.rebase", pages, (cabaret, change) => perform(cabaret, { kind: "Rebase", change })),
    plannedSequence("cabaret.toggleArchived", pages, planToggleArchived),
    sequencedAction("cabaret.toggleEndorsed", pages, toggleEndorsed),
    sequencedAction("cabaret.widenReviewing", pages, widenReviewing),
>>>>>>> banter-lethargic-qsnyrgfe
    action("cabaret.commitAll", pages, commitAll),
    action("cabaret.commitSelected", pages, (cabaret, change) => commitSelected(cabaret, pages, change)),
    action("cabaret.discardSelected", pages, (cabaret, change) => discardSelected(cabaret, pages, change)),
    sequence("cabaret.createWorkspace", pages, (cabaret) => ({
      step: async (change) => ({
        report: `created a workspace for ${await cabaret.called(change)} at ${await cabaret.workspaceAdd(change)}`,
        complete: true,
      }),
    })),
    sequence("cabaret.deleteWorkspace", pages, planDeleteWorkspaces),
    command("cabaret.gotoWorkspace", (cabaret) => gotoWorkspace(context, cabaret, pages)),
  );
  updatePageContext();
  // Leaderkey scans `leaderkey.overrides.*` contributions when it activates, which can precede
  // this extension registering its own; a rescan picks the bindings up either way.
  if (vscode.extensions.getExtension("JimmyZJX.leaderkey") !== undefined) {
    void vscode.commands.executeCommand("leaderkey.refreshConfigs").then(undefined, () => undefined);
  }
  problems.start();
  void reporting(() => takeHandoff(context, pages));
}
