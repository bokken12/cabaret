import {
  type ChangeId,
  type RepoPath,
  type RevisionId,
  type Target,
  type DiffView,
  type HomeSection,
  type Route,
} from "@cabaret/node";
import * as vscode from "vscode";

import { workspaceFolder } from "./session.js";

/** Pages: `cabaret:/<kind>/<change or section>[?land=<rev>]`, as `routeUri` writes them. */
export const SCHEME = "cabaret";

/** Every `DiffView`; the `satisfies` stops compiling until a new view is listed here. */
const DIFF_VIEWS = Object.keys({ diff: true, review: true, workspace: true } satisfies Record<DiffView, true>);

export function isDiffView(text: string | null | undefined): text is DiffView {
  return DIFF_VIEWS.some((view) => view === text);
}

/** The views whose sides are both committed. */
export type CommittedView = Exclude<DiffView, "workspace">;

/** Every `HomeSection`; the `satisfies` stops compiling until a new section is listed here. */
const HOME_SECTIONS = Object.keys({ inbox: true, outbox: true, workspaces: true } satisfies Record<HomeSection, true>);

function isHomeSection(text: string | undefined): text is HomeSection {
  return HOME_SECTIONS.some((section) => section === text);
}

export const HOME: Route = { kind: "Home", section: "inbox" };

/** A change as it now is, or as the land that the commit `land` made left it. */
export type ChangeAt = { change: ChangeId; land?: RevisionId };

export type PageKind = ReturnType<typeof pageKind> | "file";

/** What kind of page `route` opens, as its URI and the `cabaret.page` context name it. */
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

export function routeUri(route: Route): vscode.Uri {
  const path = `/${pageKind(route)}/${route.kind === "Home" ? route.section : route.change}`;
  const land = routeLand(route);
  return vscode.Uri.from({ scheme: SCHEME, path, query: land === undefined ? "" : `land=${land}` });
}

export function parseRoute(uri: vscode.Uri): Route {
  const [, kind, rest] = /^\/([^/]+)\/(.+)$/.exec(uri.path) ?? [];
  if (kind === "home" && isHomeSection(rest)) {
    return { kind: "Home", section: rest };
  }
  const land = new URLSearchParams(uri.query).get("land") ?? undefined;
  if (kind === "show" && rest !== undefined) {
    return { kind: "Show", change: rest, land };
  }
  if (isDiffView(kind) && rest !== undefined) {
    return { kind: "Files", view: kind, change: rest, land };
  }
  throw new Error(`unknown page ${uri.toString()}`);
}

/** The page a target leads to, for those that lead to one. */
export function targetRoute(target: Target | undefined): Route | undefined {
  switch (target?.kind) {
    case "Change":
      return { kind: "Show", change: target.change, land: target.land };
    case "Files":
    case "Home":
      return target;
    default:
      return undefined;
  }
}

/**
 * A link opening `route` through `cabaret.openPage`, so that a click replaces the page as Enter
 * does rather than opening beside it.
 */
export function openPageUri(route: Route): vscode.Uri {
  const query = JSON.stringify([routeUri(route).toString()]);
  return vscode.Uri.from({ scheme: "command", path: "cabaret.openPage", query });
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

export type Destination = Route | Location;

/** Go to the line numbered `line`, from one, of the file `change` has at `path`, in its workspace. */
export async function followLine({ change, path, line }: Target & { kind: "Line" }): Promise<void> {
  await vscode.commands.executeCommand("cabaret.openLine", change, { kind: "file", path, line: line - 1 });
}

export async function openFile({ path, line }: Location): Promise<void> {
  const position = new vscode.Position(line, 0);
  await vscode.window.showTextDocument(vscode.Uri.joinPath(workspaceFolder(), path), {
    selection: new vscode.Range(position, position),
  });
}
