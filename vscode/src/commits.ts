import { type Cabaret, type ChangedFile, type ChangeId } from "@cabaret/node";
import * as vscode from "vscode";

import { type Pages } from "./pages.js";
import { type Outcome } from "./sequence.js";
import { despite, words } from "./session.js";

/** Commit `files` of `change`, all when empty, asking before committing despite safeguards. */
export async function commit(cabaret: Cabaret, change: ChangeId, files: ChangedFile[]): Promise<boolean> {
  return (await despite((allow) => cabaret.commit(change, files, allow))) !== undefined;
}

export async function commitAll(cabaret: Cabaret, change: ChangeId): Promise<Outcome | undefined> {
  const called = await cabaret.called(change);
  return (await commit(cabaret, change, [])) ? { report: `committed all files to ${called}` } : undefined;
}

/** The uncommitted files selected on the active page, refusing none. */
async function selectedWorkspaceFiles(pages: Pages): Promise<ChangedFile[]> {
  const page = pages.active();
  if (page?.route.kind !== "Files" || page.route.view !== "workspace") {
    throw new Error("no uncommitted file is selected");
  }
  return page.selectedFiles();
}

export async function commitSelected(cabaret: Cabaret, pages: Pages, change: ChangeId): Promise<Outcome | undefined> {
  const called = await cabaret.called(change);
  const files = await selectedWorkspaceFiles(pages);
  if (!(await commit(cabaret, change, files))) {
    return undefined;
  }
  return { report: `committed ${words(files.map((file) => file.path))} to ${called}` };
}

export async function discardSelected(cabaret: Cabaret, pages: Pages, change: ChangeId): Promise<Outcome | undefined> {
  const called = await cabaret.called(change);
  const files = await selectedWorkspaceFiles(pages);
  const paths = words(files.map((file) => file.path));
  const discard = await vscode.window.showWarningMessage(
    `Discard the uncommitted changes to ${paths} in ${called}?`,
    { modal: true, detail: "They are not recorded anywhere, so this cannot be undone." },
    "Discard",
  );
  if (discard === undefined) {
    return undefined;
  }
  await cabaret.discard(change, files);
  return { report: `discarded ${paths} from ${called}` };
}
