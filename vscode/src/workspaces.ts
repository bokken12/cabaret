import { type Cabaret, type ChangeId, type SafeguardKind } from "@cabaret/node";
import * as vscode from "vscode";

import { type FileDiff, focusedFileDiff } from "./fileDiffs.js";
import { type Pages, show } from "./pages.js";
import { activeChange } from "./pickChange.js";
import { type Destination, type Location, openFile } from "./routes.js";
import { despite, workspaceFolder } from "./session.js";

/**
 * What a window opened on another workspace should show first, in global state since a new
 * window starts its own extension host. Dated, as the window never starts when the folder is
 * already open elsewhere, and a handoff must not surprise a later start.
 */
type Handoff = { destination: Destination; at: number };

const HANDOFF_TTL = 60_000;

const handoffKey = (dir: string): string => `handoff:${dir}`;

/** Open the workspace at `dir` in a new window, showing `destination` there. */
async function openWorkspace(
  context: vscode.ExtensionContext,
  dir: string,
  destination: Destination | undefined,
): Promise<void> {
  if (destination !== undefined) {
    const handoff: Handoff = { destination, at: Date.now() };
    await context.globalState.update(handoffKey(dir), handoff);
  }
  await vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(dir), { forceNewWindow: true });
}

/** On startup, show what a window elsewhere left for this window's workspace. */
export async function takeHandoff(context: vscode.ExtensionContext, pages: Pages): Promise<void> {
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
    await show(pages, handoff.destination);
  }
}

/** The file at the cursor on the active file diff. */
function cursorLocation({ path }: FileDiff): Location {
  // Read off whichever side holds the cursor, so only approximate on the before side.
  const line = vscode.window.activeTextEditor?.selection.active.line ?? 0;
  return { kind: "file", path, line };
}

/** The file at the cursor on the active file diff, else the active page. */
function activeDestination(pages: Pages): Destination | undefined {
  const fileDiff = focusedFileDiff();
  if (fileDiff !== undefined) {
    return cursorLocation(fileDiff);
  }
  return pages.active()?.route;
}

export async function gotoWorkspace(context: vscode.ExtensionContext, cabaret: Cabaret, pages: Pages): Promise<void> {
  const change = await activeChange(cabaret, pages);
  if (change === undefined) {
    return;
  }
  const destination = activeDestination(pages);
  const workspace = await workspaceFor(cabaret, change);
  if (workspace === undefined) {
    return;
  }
  if (workspace.kind === "Here") {
    if (destination !== undefined) {
      await show(pages, destination);
    }
  } else {
    await openWorkspace(context, workspace.path, destination);
  }
}

/** Find a change's workspace, offering to create one or check out here if it has none. */
async function workspaceFor(
  cabaret: Cabaret,
  change: ChangeId,
): Promise<{ kind: "Here" } | { kind: "Elsewhere"; path: string } | undefined> {
  const called = await cabaret.called(change);
  const placement = await cabaret.placement(change);
  switch (placement.kind) {
    case "Here":
    case "Elsewhere":
      return placement;
    case "Nowhere": {
      const offer = placement.switchable ? "Check Out Here" : "Create Workspace";
      const detail = placement.switchable
        ? `Check ${called} out in this workspace.`
        : `Create a workspace for ${called} and open it in a new window.`;
      const message = `Cabaret: ${called} is not checked out in any workspace`;
      if ((await vscode.window.showInformationMessage(message, { modal: true, detail }, offer)) === undefined) {
        return undefined;
      }
      if (!placement.switchable) {
        return { kind: "Elsewhere", path: await cabaret.workspaceAdd(change) };
      }
      const switching = (allow: Set<SafeguardKind>) => cabaret.workspaceSwitch(change, allow);
      if ((await despite(`Check ${called} out here`, "Check Out Anyway", switching)) === undefined) {
        return undefined;
      }
      return { kind: "Here" };
    }
  }
}

/** Enter on a file diff opens the file at the cursor's line in the change's workspace. */
export async function enterFile(context: vscode.ExtensionContext, cabaret: Cabaret, fileDiff: FileDiff): Promise<void> {
  if (fileDiff.land !== undefined) {
    throw new Error(`${await cabaret.called(fileDiff.change)} as it landed is in no workspace`);
  }
  await openInWorkspace(context, cabaret, fileDiff.change, cursorLocation(fileDiff));
}

/** Open `location` in `change`'s workspace, in this window if it is the one here. */
export async function openInWorkspace(
  context: vscode.ExtensionContext,
  cabaret: Cabaret,
  change: ChangeId,
  location: Location,
): Promise<void> {
  const workspace = await workspaceFor(cabaret, change);
  if (workspace === undefined) {
    return;
  }
  if (workspace.kind === "Here") {
    await openFile(location);
  } else {
    await openWorkspace(context, workspace.path, location);
  }
}
