import {
  type Cabaret,
  type ChangedFile,
  type ChangeId,
  type RepoPath,
  type RevisionId,
  type DiffView,
} from "@cabaret/node";
import * as vscode from "vscode";

import { type ChangeAt, isDiffView, SCHEME } from "./routes.js";
import { openCabaret, words } from "./session.js";

export const BLOB_SCHEME = "cabaret-blob";

/**
 * One file of a change's `view`, as a two-sided diff shows it. The `tip` is the change's when the
 * diff was opened, so an action on the diff acts on what it shows even once the change moves on.
 */
export type FileDiff = { view: DiffView; change: ChangeId; land?: RevisionId; path: RepoPath; tip: RevisionId };

/** The files of a diff tab: one for a two-sided diff, several for a multi-file diff. */
export type FilesDiff = Omit<FileDiff, "path"> & { paths: [RepoPath, ...RepoPath[]] };

/**
 * `cabaret-blob:/<blob path>?view=<view>&change=<id>&path=<path>&tip=<rev>[&land=<rev>][&revision=<rev>]`:
 * the text at `blobPath` in that revision, or empty with no revision, as one side of the file diff
 * the query names. The blob's own path differs from the diff's for the before side of a rename.
 */
function blobUri({ land, ...diff }: FileDiff, revision: RevisionId | undefined, blobPath: RepoPath): vscode.Uri {
  const query = new URLSearchParams(diff);
  if (land !== undefined) {
    query.set("land", land);
  }
  if (revision !== undefined) {
    query.set("revision", revision);
  }
  return vscode.Uri.from({ scheme: BLOB_SCHEME, path: `/${blobPath}`, query: query.toString() });
}

/** The file diff a blob is a side of. */
export function blobFileDiff(uri: vscode.Uri): FileDiff {
  const query = new URLSearchParams(uri.query);
  const [view, change, path, tip] = [query.get("view"), query.get("change"), query.get("path"), query.get("tip")];
  if (!isDiffView(view) || change === null || path === null || tip === null) {
    throw new Error(`${uri.toString()} names no file diff`);
  }
  return { view, change, land: query.get("land") ?? undefined, path, tip };
}

export class BlobProvider implements vscode.TextDocumentContentProvider {
  async provideTextDocumentContent(uri: vscode.Uri): Promise<string> {
    const revision = new URLSearchParams(uri.query).get("revision");
    return revision === null ? "" : ((await openCabaret().blob(revision, uri.path.slice(1))) ?? "");
  }
}

/** A side of a two-sided diff that is one of our blobs; a file diff of ours has at least one. */
function blobSide(input: vscode.TabInputTextDiff): vscode.Uri | undefined {
  return [input.modified, input.original].find((uri) => uri.scheme === BLOB_SCHEME);
}

/** The file diffs of ours a tab shows, with their sides: one in a diff, several in a multi-file diff. */
export function tabFileDiffs(tab: vscode.Tab | undefined): { sides: vscode.TabInputTextDiff; diff: FileDiff }[] {
  const input = tab?.input;
  const inputs =
    input instanceof vscode.TabInputTextDiff
      ? [input]
      : input instanceof vscode.TabInputTextMultiDiff
        ? input.textDiffs
        : [];
  const blobs = inputs.map(blobSide);
  if (blobs.every((blob) => blob === undefined)) {
    return [];
  }
  return inputs.map((sides, index) => {
    const blob = blobs[index];
    if (blob === undefined) {
      throw new Error(`${sides.modified.toString()} is diffed alongside cabaret files but is not one`);
    }
    return { sides, diff: blobFileDiff(blob) };
  });
}

/** The files the active tab diffs, if it is a file diff or multi-file diff of ours. */
export function activeFilesDiff(): FilesDiff | undefined {
  const [first, ...rest] = tabFileDiffs(vscode.window.tabGroups.activeTabGroup.activeTab).map(({ diff }) => diff);
  if (first === undefined) {
    return undefined;
  }
  const { view, change, land, tip } = first;
  const stray = rest.find(
    (diff) => diff.view !== view || diff.change !== change || diff.land !== land || diff.tip !== tip,
  );
  if (stray !== undefined) {
    throw new Error(`${stray.path} is not in the ${view} of ${change} at ${tip} like the rest of its tab`);
  }
  return { view, change, land, tip, paths: [first.path, ...rest.map((diff) => diff.path)] };
}

/** The file diff holding the cursor on the active tab: in a multi-file diff, the focused file's. */
export function focusedFileDiff(): FileDiff | undefined {
  const diffs = tabFileDiffs(vscode.window.tabGroups.activeTabGroup.activeTab);
  const cursor = vscode.window.activeTextEditor?.document.uri.toString();
  const focused =
    diffs.length === 1
      ? diffs[0]
      : diffs.find(({ sides }) => [sides.original, sides.modified].some((uri) => uri.toString() === cursor));
  return focused?.diff;
}

/** Whether a tab shows one of our pages, file diffs or multi-file diffs. */
function isCabaretTab(tab: vscode.Tab): boolean {
  const input = tab.input;
  return (input instanceof vscode.TabInputText && input.uri.scheme === SCHEME) || tabFileDiffs(tab).length > 0;
}

/**
 * `open` something, then close the cabaret tab it was opened from unless it was reopened: moving
 * around cabaret replaces the view, as in a browser, rather than piling up tabs.
 */
export async function replacingActive(open: () => Promise<void>): Promise<void> {
  const from = vscode.window.tabGroups.activeTabGroup.activeTab;
  await open();
  if (from !== undefined && isCabaretTab(from) && from !== vscode.window.tabGroups.activeTabGroup.activeTab) {
    await vscode.window.tabGroups.close(from);
  }
}

/**
 * `files` of `change`'s `view` as two-sided diffs, every side read at one tip; files no longer in
 * the view are left out.
 */
async function fileDiffSides(
  cabaret: Cabaret,
  view: DiffView,
  at: ChangeAt,
  files: ChangedFile[],
): Promise<{ before: vscode.Uri; after: vscode.Uri }[]> {
  const { change, land } = at;
  const { tip, files: diffs } = await cabaret.viewDiff(
    change,
    view,
    files.map((file) => file.path),
    land,
  );
  return diffs.map(({ file, before, after }) => {
    const diff: FileDiff = { view, change, land, path: file.path, tip };
    const from = "from" in file ? file.from : file.path;
    return { before: blobUri(diff, before, from), after: blobUri(diff, after, file.path) };
  });
}

async function diffTitle(
  cabaret: Cabaret,
  subject: string,
  view: DiffView,
  { change, land }: ChangeAt,
): Promise<string> {
  const note = { diff: "", review: ", unreviewed", workspace: ", uncommitted" }[view];
  const { title } = await cabaret.change(change);
  return `${subject} (${title ?? change}${note}${land === undefined ? "" : ", as landed"})`;
}

export async function openFileDiff(cabaret: Cabaret, view: DiffView, at: ChangeAt, file: ChangedFile): Promise<void> {
  const { change } = at;
  const [sides] = await fileDiffSides(cabaret, view, at, [file]);
  if (sides === undefined) {
    throw new Error(`${file.path} is no longer in ${await cabaret.called(change)}'s ${view}`);
  }
  const { before, after } = sides;
  const title = await diffTitle(cabaret, file.path, view, at);
  // Pinned: a preview would take over the tab about to be closed.
  const options = { preview: false } satisfies vscode.TextDocumentShowOptions;
  await replacingActive(async () => {
    await vscode.commands.executeCommand("vscode.diff", before, after, title, options);
  });
}

/** Several files of a change's `view` in one multi-file diff; a lone file in a plain file diff. */
export async function openFileDiffs(
  cabaret: Cabaret,
  view: DiffView,
  at: ChangeAt,
  files: ChangedFile[],
): Promise<void> {
  const { change } = at;
  const [only, ...rest] = files;
  if (only === undefined) {
    throw new Error(`no files of ${await cabaret.called(change)} to diff`);
  }
  if (rest.length === 0) {
    await openFileDiff(cabaret, view, at, only);
    return;
  }
  const sides = await fileDiffSides(cabaret, view, at, files);
  if (sides.length === 0) {
    throw new Error(
      `${words(files.map((file) => file.path))} is no longer in ${await cabaret.called(change)}'s ${view}`,
    );
  }
  const title = await diffTitle(cabaret, `${sides.length} files`, view, at);
  const resources = sides.map(({ before, after }) => [after, before, after]);
  await replacingActive(async () => {
    await vscode.commands.executeCommand("vscode.changes", title, resources);
    // Pinned, as `vscode.changes` offers no option to open it so.
    await vscode.commands.executeCommand("workbench.action.keepEditor");
  });
}
