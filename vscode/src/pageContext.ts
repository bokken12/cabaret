import { type RevisionId } from "@cabaret/node";
import * as vscode from "vscode";

import { activeFilesDiff } from "./fileDiffs.js";
import { type Pages } from "./pages.js";
import { routeLand } from "./routes.js";

/** The land the active file diff or page shows its change as left by, if any. */
export function activeLand(pages: Pages): RevisionId | undefined {
  const page = pages.active();
  return activeFilesDiff()?.land ?? (page === undefined ? undefined : routeLand(page.route));
}

/** Expose the view of the active file diff as the `cabaret.view` context, for keybindings to scope to. */
export function updatePageContext(): void {
  vscode.commands.executeCommand("setContext", "cabaret.view", activeFilesDiff()?.view);
}
