import { type Cabaret, type Identity } from "@cabaret/node";
import * as vscode from "vscode";

import { activeFilesDiff } from "./fileDiffs.js";
import { type Pages } from "./pages.js";
import { HOME } from "./routes.js";
import { openCabaret, reporting, viewAs, viewer } from "./session.js";

/** Someone to view as: one of those the changes know, yourself first, or anyone typed in full. */
async function pickViewer(cabaret: Cabaret): Promise<Identity | undefined> {
  const [you, people] = await Promise.all([cabaret.identity(), cabaret.people()]);
  const current = viewer() ?? you;
  const candidates = [...new Set([you, ...people])].filter((person) => person !== current);
  const items = candidates.map((label) => ({ label, description: label === you ? "you" : undefined }));
  const picker = vscode.window.createQuickPick();
  picker.title = `Cabaret: View As (now ${current})`;
  picker.placeholder = "Email of whoever to see pages as";
  picker.items = items;
  return new Promise((resolve) => {
    picker.onDidChangeValue((value) => {
      const typed = value.trim();
      const known = candidates.some((person) => person.includes(typed));
      picker.items = known ? items : [...items, { label: typed }];
    });
    picker.onDidAccept(() => {
      resolve(picker.selectedItems[0]?.label);
      picker.hide();
    });
    picker.onDidHide(() => {
      resolve(undefined);
      picker.dispose();
    });
    picker.show();
  });
}

/**
 * `@`: show pages as someone else sees them, or as you do again, until told otherwise. The status
 * bar says whose perspective it is while it is not yours.
 */
export function registerPerspective(pages: Pages): vscode.Disposable {
  const status = vscode.window.createStatusBarItem("cabaret.perspective", vscode.StatusBarAlignment.Left);
  status.name = "Cabaret Perspective";
  status.command = "cabaret.viewAs";
  status.tooltip = "Cabaret shows pages as they see them, and changes nothing. Click to view as someone else.";
  status.backgroundColor = new vscode.ThemeColor("statusBarItem.warningBackground");
  const change = async (named: Identity | undefined) => {
    const picked = named ?? (await pickViewer(openCabaret()));
    if (picked === undefined) {
      return;
    }
    await viewAs(picked);
    const viewing = viewer();
    if (viewing === undefined) {
      status.hide();
    } else {
      status.text = `$(eye) Viewing as ${viewing}`;
      status.show();
    }
    const onPage = pages.active() !== undefined || activeFilesDiff() !== undefined;
    await (onPage ? pages.refreshOpen() : pages.open(HOME));
  };
  return vscode.Disposable.from(
    status,
    vscode.commands.registerCommand("cabaret.viewAs", (named?: Identity) => reporting(() => change(named))),
  );
}
