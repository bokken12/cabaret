import * as vscode from "vscode";

import { errorMessage, openCabaret, reporting } from "./session.js";

/** Seconds until a window that is not to sync sees whether it now is. */
const RECHECK = 60;

/**
 * Sync with origin every `cabaret.vscode.syncInterval` seconds, so that others' changes show up
 * without anyone asking; the refs they move refresh the pages.
 */
export function syncPeriodically(): vscode.Disposable {
  let stopped = false;
  let next: NodeJS.Timeout | undefined;
  // An unreachable origin fails every sync, so report only the first of a run of failures.
  let failing = false;
  const sync = async () => {
    const cabaret = openCabaret();
    const seconds = cabaret.syncInterval();
    if (seconds !== null && cabaret.hasOrigin()) {
      try {
        await cabaret.sync();
        failing = false;
      } catch (error) {
        if (!failing) {
          void vscode.window.showErrorMessage(`Cabaret: syncing with origin failed: ${errorMessage(error)}`);
        }
        failing = true;
      }
    }
    if (!stopped) {
      next = setTimeout(() => void reporting(sync), (seconds ?? RECHECK) * 1000);
    }
  };
  void reporting(sync);
  return new vscode.Disposable(() => {
    stopped = true;
    clearTimeout(next);
  });
}

/**
 * Call `changed` whenever the repository's refs move, which every change to what pages show does,
 * from this window or elsewhere.
 */
export function watchRepository(changed: () => Promise<void>): vscode.Disposable {
  // TODO-someday(joel): uncommitted edits move no ref, so the workspace page of a workspace no
  // window saves into waits to come into view.
  const refs = new vscode.RelativePattern(
    vscode.Uri.file(openCabaret().commonDir()),
    "{HEAD,packed-refs,refs/**,worktrees/*/HEAD}",
  );
  const watcher = vscode.workspace.createFileSystemWatcher(refs);
  let settling: NodeJS.Timeout | undefined;
  // One transaction writes several refs, so wait for them to settle.
  const settle = () => {
    clearTimeout(settling);
    settling = setTimeout(() => void reporting(changed), 100);
  };
  return vscode.Disposable.from(
    watcher,
    watcher.onDidCreate(settle),
    watcher.onDidChange(settle),
    watcher.onDidDelete(settle),
    new vscode.Disposable(() => clearTimeout(settling)),
  );
}
