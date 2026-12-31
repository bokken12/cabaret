import type { ChangeId } from "@cabaret/ui/messages";
import * as vscode from "vscode";

import { CrHighlights } from "./crHighlights.js";
import { CrProblems } from "./crs.js";
import { syncPeriodically, watchRepository } from "./repository.js";
import { openCabaret, reporting } from "./session.js";
import { changePage, HOME, Ui } from "./ui.js";
import { type Destination, goTo, takeHandoff } from "./workspaces.js";

export function activate(context: vscode.ExtensionContext) {
  let watching: vscode.Disposable | undefined;
  const ui: Ui = new Ui(context.extensionUri, {
    // From when it is first shown, as a window not on a repository has none to watch or sync with.
    onShow: () => {
      watching ??= vscode.Disposable.from(
        watchRepository(async () => ui.moved()),
        syncPeriodically(),
      );
    },
    goTo: (destination) => goTo(context, ui, destination),
  });
  const problems = new CrProblems();
  const command = (name: string, run: () => Promise<void>) =>
    vscode.commands.registerCommand(name, () => reporting(run));
  context.subscriptions.push(
    problems,
    new CrHighlights(problems.onDidFind),
    ui,
    new vscode.Disposable(() => watching?.dispose()),
    // Coming back to the window, as from a terminal, is when changes made outside it show up.
    vscode.window.onDidChangeWindowState(({ focused }) => {
      if (focused) {
        ui.moved();
        void problems.refresh();
      }
    }),
    vscode.workspace.onDidSaveTextDocument(() => {
      ui.moved();
      void problems.refresh();
    }),
    command("cabaret.home", async () => ui.show(HOME)),
    command("cabaret.showChange", async () => ui.show(changePage(await checkedOutHere()))),
    command("cabaret.workspaceDiff", async () => ui.show(changePage(await checkedOutHere(), "workspace"))),
    command("cabaret.showCrs", () => problems.show()),
    vscode.commands.registerCommand("cabaret.goTo", (destination: Destination) =>
      reporting(() => goTo(context, ui, destination)),
    ),
  );
  // Leaderkey scans `leaderkey.overrides.*` contributions when it activates, which can precede
  // this extension registering its own; a rescan picks the bindings up either way.
  if (vscode.extensions.getExtension("JimmyZJX.leaderkey") !== undefined) {
    void vscode.commands.executeCommand("leaderkey.refreshConfigs").then(undefined, () => undefined);
  }
  problems.start();
  void reporting(() => takeHandoff(context, ui));
}

async function checkedOutHere(): Promise<ChangeId> {
  const change = await openCabaret().currentChange();
  if (change === null) {
    throw new Error("no change is checked out here");
  }
  return change as ChangeId;
}
