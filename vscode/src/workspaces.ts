/** Going to changes in the workspaces they are checked out in, each open in a window of its own. */

import type { ChangeId, Line } from "@cabaret/ui/messages";
import * as vscode from "vscode";

import { openCabaret, workspaceFolder } from "./session.js";
import { type Ui, changePage } from "./ui.js";

/** A line of a change's code, or the change in the UI. */
export type Destination = ({ kind: "line" } & Line) | { kind: "change"; change: ChangeId };

/**
 * What a window opened on another workspace should show first, in global state since a new
 * window starts its own extension host. Dated, as the window never starts when the folder is
 * already open elsewhere, and a handoff must not surprise a later start.
 */
type Handoff = { destination: Destination; at: number };

const HANDOFF_TTL = 60_000;

const handoffKey = (dir: string): string => `handoff:${dir}`;

async function show(destination: Destination, ui: Ui): Promise<void> {
  if (destination.kind === "change") {
    ui.show(changePage(destination.change));
    return;
  }
  const { path, line } = destination;
  const position = new vscode.Position(line - 1, 0);
  await vscode.window.showTextDocument(vscode.Uri.joinPath(workspaceFolder(), path), {
    selection: new vscode.Range(position, position),
  });
}

/** On startup, show what a window elsewhere left for this window's workspace. */
export async function takeHandoff(context: vscode.ExtensionContext, ui: Ui): Promise<void> {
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
    await show(handoff.destination, ui);
  }
}

/** Show `destination` in the workspace its change is checked out in, in this window if that is the one here. */
export async function goTo(context: vscode.ExtensionContext, ui: Ui, destination: Destination): Promise<void> {
  const workspace = await openCabaret().checkedOut(destination.change);
  if (workspace === null) {
    throw new Error("that change is no longer checked out");
  }
  if (workspace.here) {
    await show(destination, ui);
    return;
  }
  const handoff: Handoff = { destination, at: Date.now() };
  await context.globalState.update(handoffKey(workspace.path), handoff);
  await vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(workspace.path), { forceNewWindow: true });
}
