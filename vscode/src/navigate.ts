import { type ActionKind, type Cabaret, type ChangedFile, type ChangeId } from "@cabaret/node";
import * as vscode from "vscode";

import {
  activeFilesDiff,
  type FilesDiff,
  focusedFileDiff,
  openFileDiff,
  openFileDiffs,
  tabFileDiffs,
} from "./fileDiffs.js";
import { activeLand } from "./pageContext.js";
import { type Page, type Pages } from "./pages.js";
import { activeChange, changeItems } from "./pickChange.js";
import { type CommittedView, enclosing, pageKind } from "./routes.js";
import { notify } from "./sequence.js";
import { perform, words } from "./session.js";
import { enterFile } from "./workspaces.js";

type Direction = "up" | "down";

/**
 * `d`/`r`: the change's diff or review page, or from a file diff of the other committed view,
 * the same files seen in `view`; files with nothing left in `view` are dropped, and with none
 * left it falls back to the page.
 */
export async function switchView(cabaret: Cabaret, pages: Pages, view: CommittedView): Promise<void> {
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined && filesDiff.view !== "workspace") {
    const { change, land, paths } = filesDiff;
    const files = (await cabaret.viewFiles(change, view, land)).filter((file) => paths.includes(file.path));
    const missing = paths.filter((path) => !files.some((file) => file.path === path));
    if (missing.length > 0) {
      vscode.window.setStatusBarMessage(
        `Cabaret: ${words(missing)} has nothing ${view === "review" ? "unreviewed" : "changed"} in ${await cabaret.called(change)}`,
        3000,
      );
    }
    await (files.length === 0
      ? pages.open({ kind: "Files", view, change, land })
      : openFileDiffs(cabaret, view, filesDiff, files));
    return;
  }
  const change = await activeChange(cabaret, pages);
  if (change !== undefined) {
    await pages.open({ kind: "Files", view, change, land: activeLand(pages) });
  }
}

/** On a file diff, `^`/`$` go to the file above or below its files in the same view of the change. */
async function stepFile(cabaret: Cabaret, filesDiff: FilesDiff, direction: Direction): Promise<void> {
  const { view, change, land, paths } = filesDiff;
  const files = await cabaret.viewFiles(change, view, land);
  const shown = (file: ChangedFile) => paths.includes(file.path);
  const index = direction === "up" ? files.findIndex(shown) : files.findLastIndex(shown);
  const edge = files[index];
  if (edge === undefined) {
    throw new Error(`${words(paths)} is no longer in ${await cabaret.called(change)}'s diff`);
  }
  const file = files[direction === "up" ? index - 1 : index + 1];
  if (file === undefined) {
    const end = direction === "up" ? "first" : "last";
    vscode.window.setStatusBarMessage(
      `Cabaret: ${edge.path} is the ${end} file in ${await cabaret.called(change)}`,
      3000,
    );
    return;
  }
  await openFileDiff(cabaret, view, filesDiff, file);
}

/**
 * Step from the change the active page is about to one of its parents or children, as it now is,
 * opening the same kind of page for it as a change's page is. On a file diff, step between the
 * change's files.
 */
export async function step(cabaret: Cabaret, pages: Pages, direction: Direction): Promise<void> {
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined) {
    await stepFile(cabaret, filesDiff, direction);
    return;
  }
  const page = pages.active();
  const from = page?.change();
  if (page === undefined || from === undefined) {
    return;
  }
  const relation = direction === "up" ? "parents" : "children";
  const candidates = [...(direction === "up" ? (await cabaret.change(from)).parents : await cabaret.children(from))];
  if (candidates.length === 0) {
    vscode.window.setStatusBarMessage(`Cabaret: ${await cabaret.called(from)} has no ${relation}`, 3000);
    return;
  }
  const to =
    candidates.length === 1
      ? candidates[0]
      : (
          await vscode.window.showQuickPick(await changeItems(cabaret, candidates), {
            title: `Cabaret: ${relation} of ${await cabaret.called(from)}`,
          })
        )?.change;
  if (to === undefined) {
    return;
  }
  const { route } = page;
  await pages.open(route.kind === "Home" ? { kind: "Show", change: to } : { ...route, change: to, land: undefined });
}

/**
 * Enter: follow whatever the cursor is on, or diff the files selected on a view's page all at
 * once; on a file diff, into the file itself.
 */
export async function stepIn(context: vscode.ExtensionContext, cabaret: Cabaret, pages: Pages): Promise<void> {
  const fileDiff = focusedFileDiff();
  if (fileDiff !== undefined) {
    await enterFile(context, cabaret, fileDiff);
    return;
  }
  const page = pages.active();
  await (page?.selecting ? diffSelected(cabaret, page) : page?.follow());
}

/** Escape: out one scope, a file diff into the view it came from. */
export async function stepOut(pages: Pages): Promise<void> {
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined) {
    const { view, change, land } = filesDiff;
    await pages.open({ kind: "Files", view, change, land });
    return;
  }
  const page = pages.active();
  const out = page === undefined ? undefined : enclosing(page.route);
  if (out !== undefined) {
    await pages.open(out);
  }
}

/** Enter over a selection on a view's page: the selected files side by side in a multi-file diff. */
async function diffSelected(cabaret: Cabaret, page: Page): Promise<void> {
  const { route } = page;
  if (route.kind !== "Files") {
    throw new Error(`the ${pageKind(route)} page lists no files to diff`);
  }
  await openFileDiffs(cabaret, route.view, route, await page.selectedFiles());
}

async function performMark(cabaret: Cabaret, change: ChangeId, mark: ActionKind & { kind: "Mark" }): Promise<void> {
  const done = await perform(cabaret, change, mark);
  if (done !== undefined) {
    notify(done.report);
  }
}

/**
 * `! m` on a file diff: record its files as reviewed up to the tip the diff shows, then move on to
 * the next file in the view as `$` would; after the last, wrap to the view's first file still
 * unreviewed, or back to the view's page once none is. A workspace diff shows nothing committed
 * to review.
 */
async function markFiles(cabaret: Cabaret, pages: Pages, { view, change, land, paths, tip }: FilesDiff): Promise<void> {
  if (view === "workspace") {
    throw new Error(`${words(paths)} is uncommitted in ${await cabaret.called(change)}; commit it to review it`);
  }
  // Found before marking, which takes the files out of the review view.
  const files = await cabaret.viewFiles(change, view, land);
  const index = files.findLastIndex((file) => paths.includes(file.path));
  if (index === -1) {
    throw new Error(`${words(paths)} is no longer in ${await cabaret.called(change)}'s diff`);
  }
  await performMark(cabaret, change, { kind: "Mark", land, tip, paths: new Set(paths) });
  const unreviewed = new Set((await cabaret.viewFiles(change, "review", land)).map((file) => file.path));
  const next = files[index + 1] ?? files.find((file) => unreviewed.has(file.path));
  await (next === undefined
    ? pages.open({ kind: "Files", view, change, land })
    : openFileDiff(cabaret, view, { change, land }, next));
}

/** `! m` on a diff or review page: record the selected files as reviewed up to the change's tip. */
async function markSelected(cabaret: Cabaret, pages: Pages, page: Page): Promise<void> {
  const { route } = page;
  if (route.kind !== "Files" || route.view === "workspace") {
    throw new Error(`the ${pageKind(route)} page lists nothing to review`);
  }
  const paths = (await page.selectedFiles()).map((file) => file.path);
  const { tip } = await cabaret.viewDiff(route.change, route.view, paths, route.land);
  await performMark(cabaret, route.change, { kind: "Mark", land: route.land, tip, paths: new Set(paths) });
  await pages.refreshOpen();
}

/**
 * `! m`: mark reviewed what is on screen, a file diff or the files selected on a page. The title
 * bar button passes its diff as `clicked`, whose group a click leaves unfocused.
 */
export async function mark(cabaret: Cabaret, pages: Pages, clicked: vscode.Uri | undefined): Promise<void> {
  const active = tabFileDiffs(vscode.window.tabGroups.activeTabGroup.activeTab);
  if (clicked !== undefined && !active.some(({ sides }) => sides.modified.toString() === clicked.toString())) {
    throw new Error("focus the diff to mark it");
  }
  const filesDiff = activeFilesDiff();
  if (filesDiff !== undefined) {
    await markFiles(cabaret, pages, filesDiff);
    return;
  }
  const page = pages.active();
  if (page !== undefined) {
    await markSelected(cabaret, pages, page);
  }
}
