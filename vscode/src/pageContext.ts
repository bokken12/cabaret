import { type RevisionId } from "@cabaret/node";
import * as vscode from "vscode";

import { activeFilesDiff } from "./fileDiffs.js";
import { type Pages } from "./pages.js";
import { type PageKind, pageKind, routeLand } from "./routes.js";

/** The pages whose `!` keys act on their change; the workspace page's commit its files instead. */
const ACTS_ON_CHANGE: PageKind[] = ["home", "show", "diff", "review"];

/** The land the active file diff or page shows its change as left by, if any. */
export function activeLand(pages: Pages): RevisionId | undefined {
  const page = pages.active();
  return activeFilesDiff()?.land ?? (page === undefined ? undefined : routeLand(page.route));
}

/**
 * Expose the active page's kind as the `cabaret.page` context, on a file diff its view as
 * `cabaret.view`, whether it shows a change as a land left it as `cabaret.landed`, and whether
 * its `!` keys act on its change as `cabaret.actsOnChange`, so keybindings can scope to pages.
 * A change as it landed can only be reviewed.
 */
export function updatePageContext(pages: Pages): void {
  const filesDiff = activeFilesDiff();
  const page = pages.active();
  const kind: PageKind | undefined =
    filesDiff !== undefined ? "file" : page === undefined ? undefined : pageKind(page.route);
  const landed = activeLand(pages) !== undefined;
  vscode.commands.executeCommand("setContext", "cabaret.page", kind);
  vscode.commands.executeCommand("setContext", "cabaret.view", filesDiff?.view);
  vscode.commands.executeCommand("setContext", "cabaret.landed", landed);
  const actsOnChange = kind !== undefined && ACTS_ON_CHANGE.includes(kind) && !landed;
  vscode.commands.executeCommand("setContext", "cabaret.actsOnChange", actsOnChange);
}
