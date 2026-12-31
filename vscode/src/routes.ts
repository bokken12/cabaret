import { type ChangeId, type RepoPath, type RevisionId, type Link, type DiffView, type Route } from "@cabaret/node";
import * as vscode from "vscode";

import { workspaceFolder } from "./session.js";

/** Every `DiffView`; the `satisfies` stops compiling until a new view is listed here. */
const DIFF_VIEWS = Object.keys({ diff: true, review: true, workspace: true } satisfies Record<DiffView, true>);

export function isDiffView(text: string | null | undefined): text is DiffView {
  return DIFF_VIEWS.some((view) => view === text);
}

/** The views whose sides are both committed. */
export type CommittedView = Exclude<DiffView, "workspace">;

export const HOME: Route = { kind: "Home", section: "inbox" };

/** A change as it now is, or as the land that the commit `land` made left it. */
export type ChangeAt = { change: ChangeId; land?: RevisionId };

/** What kind of page `route` opens. */
export function pageKind(route: Route): "home" | "show" | DiffView {
  switch (route.kind) {
    case "Home":
      return "home";
    case "Show":
      return "show";
    case "Files":
      return route.view;
  }
}

/** The land a route's change is shown as left by, if any. */
export function routeLand(route: Route): RevisionId | undefined {
  return route.kind === "Home" ? undefined : route.land;
}

/**
 * The scope enclosing a page: a change's diffs sit in its show page, which sits in home, or as a
 * land left it in the change as it now is.
 */
export function enclosing(route: Route): Route | undefined {
  switch (route.kind) {
    case "Home":
      return undefined;
    case "Show":
      return route.land === undefined ? HOME : { kind: "Show", change: route.change };
    case "Files":
      return { kind: "Show", change: route.change, land: route.land };
  }
}

/** A file in the workspace, as Enter on a file diff leads to. */
export type Location = { kind: "file"; path: RepoPath; line: number };

/** A change in the web UI. */
export type InUi = { kind: "Ui"; change: ChangeId };

export type Destination = Route | Location;

/** Go to the line numbered `line`, from one, of the file `change` has at `path`, in its workspace. */
export async function followLine({ change, path, line }: Link & { kind: "Line" }): Promise<void> {
  await vscode.commands.executeCommand("cabaret.openLine", change, { kind: "file", path, line: line - 1 });
}

export async function openFile({ path, line }: Location): Promise<void> {
  const position = new vscode.Position(line, 0);
  await vscode.window.showTextDocument(vscode.Uri.joinPath(workspaceFolder(), path), {
    selection: new vscode.Range(position, position),
  });
}
