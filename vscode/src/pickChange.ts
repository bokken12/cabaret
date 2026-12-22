import { type Cabaret, type ChangeId } from "@cabaret/node";
import * as vscode from "vscode";

import { DESCRIPTION_SCHEME, descriptionChange } from "./descriptions.js";
import { activeFilesDiff } from "./fileDiffs.js";
import { type Pages } from "./pages.js";
import { command } from "./session.js";

/**
 * The change the active file diff or page is about, or a workspace file's checked-out one; where
 * nothing on screen implies a change, one picked by the user, undefined if they decline.
 */
export async function activeChange(cabaret: Cabaret, pages: Pages): Promise<ChangeId | undefined> {
  return (await impliedChange(cabaret, pages)) ?? pickChange(cabaret, "Cabaret: Choose Change");
}

/** A new change with no parent in view most often wants to start off trunk, so skip the picker. */
export async function parentForNewChange(cabaret: Cabaret, pages: Pages): Promise<ChangeId> {
  return (await impliedChange(cabaret, pages)) ?? cabaret.trunk();
}

async function impliedChange(cabaret: Cabaret, pages: Pages): Promise<ChangeId | undefined> {
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined) {
    return filesDiff.change;
  }
  const page = pages.active();
  if (page !== undefined) {
    return page.change();
  }
  const uri = vscode.window.activeTextEditor?.document.uri;
  if (uri === undefined) {
    return undefined;
  }
  if (uri.scheme === DESCRIPTION_SCHEME) {
    return descriptionChange(uri);
  }
  return vscode.workspace.getWorkspaceFolder(uri) === undefined
    ? undefined
    : ((await cabaret.currentChange()) ?? undefined);
}

/** `run` on the change the active page is about, or one the user picks; nothing if they decline. */
export function onChange(
  name: string,
  pages: Pages,
  run: (cabaret: Cabaret, change: ChangeId) => Promise<void>,
): vscode.Disposable {
  return command(name, async (cabaret) => {
    const change = await activeChange(cabaret, pages);
    if (change !== undefined) {
      await run(cabaret, change);
    }
  });
}

type ChangeItem = vscode.QuickPickItem & { change: ChangeId };

/** Picker entries named by title, those titled alike told apart by their ids dimmed beside it. */
export async function changeItems(
  cabaret: Cabaret,
  changes: Iterable<ChangeId>,
  current?: ChangeId,
): Promise<ChangeItem[]> {
  const titles = await cabaret.titles();
  const listed = [...changes];
  return listed.map((change) => {
    const title = titles[change];
    const shared = title !== undefined && listed.some((other) => other !== change && titles[other] === title);
    const notes = [shared ? change : undefined, change === current ? "current" : undefined];
    return { label: title ?? change, description: notes.filter((note) => note !== undefined).join(" · "), change };
  });
}

export async function pickChange(cabaret: Cabaret, title: string): Promise<ChangeId | undefined> {
  const items = await changeItems(cabaret, await cabaret.changes(), (await cabaret.currentChange()) ?? undefined);
  const picked = await vscode.window.showQuickPick(items, {
    title,
    placeHolder: items.length === 0 ? "no changes" : undefined,
  });
  return picked?.change;
}
