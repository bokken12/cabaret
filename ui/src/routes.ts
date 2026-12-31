/** The UI's pages, and moving between them. */

import { createContext, useContext, useEffect, useState } from "react";

import type { ChangeId, DiffView, RepoPath, RevisionId } from "./api.generated";
import { host } from "./host";

/** A change as it now is, or as the land that the commit `land` made left it. */
export type At = { change: ChangeId; land: RevisionId | null };

export type Tab = "overview" | DiffView;

/** A file one of a change's views diffs, and maybe a line of it, counted from one. */
export type FileAt = { path: RepoPath; line?: number };

export type Route = { kind: "home" } | ({ kind: "change"; tab: "overview" } & At) | FilesRoute;

/** One of a change's views: its files, or how one of them differs, or several together. */
export type FilesRoute = { kind: "change"; tab: DiffView; file?: FileAt; others?: RepoPath[] } & At;

const TABS: Tab[] = ["overview", "diff", "review", "workspace"];
const CHANGES = "/changes/";

export function href(route: Route): string {
  if (route.kind === "home") {
    return "/";
  }
  const { change, land, tab } = route;
  // An id may hold slashes, which are not to be the path's own.
  let path = `${CHANGES}${encodeURIComponent(change)}`;
  const query = new URLSearchParams();
  if (land !== null) {
    query.set("land", land);
  }
  if (tab !== "overview") {
    path += `/${tab}`;
    if (route.file !== undefined) {
      path += `/${route.file.path.split("/").map(encodeURIComponent).join("/")}`;
      if (route.file.line !== undefined) {
        query.set("line", String(route.file.line));
      }
      route.others?.forEach((path) => query.append("with", path));
    }
  }
  return query.size === 0 ? path : `${path}?${query}`;
}

/** The page at a URL, home for one that is of none. */
export function parse({ pathname, searchParams }: URL): Route {
  if (!pathname.startsWith(CHANGES)) {
    return { kind: "home" };
  }
  const [change = "", name = "overview", ...within] = pathname.slice(CHANGES.length).split("/");
  const tab = TABS.find((tab) => tab === name);
  if (change === "" || tab === undefined) {
    return { kind: "home" };
  }
  const land = searchParams.get("land") as RevisionId | null;
  const at = { kind: "change", change: decodeURIComponent(change) as ChangeId, land } as const;
  if (tab === "overview" || within.length === 0) {
    return { ...at, tab };
  }
  const file: FileAt = { path: within.map(decodeURIComponent).join("/") as RepoPath };
  const line = Number(searchParams.get("line"));
  if (Number.isSafeInteger(line) && line > 0) {
    file.line = line;
  }
  const others = searchParams.getAll("with") as RepoPath[];
  return others.length === 0 ? { ...at, tab, file } : { ...at, tab, file, others };
}

export type Navigate = (to: Route, how?: "push" | "replace") => void;

export const Navigation = createContext<Navigate>(() => {
  throw new Error("nothing here to navigate");
});

export const useNavigate = (): Navigate => useContext(Navigation);

/** Where the UI is, kept in the URL where there is one. */
export function useRoute(): [Route, Navigate] {
  const [route, setRoute] = useState<Route>(() =>
    host.kind === "browser" ? parse(new URL(location.href)) : { kind: "home" },
  );
  useEffect(() => {
    if (host.kind === "browser") {
      const back = () => setRoute(parse(new URL(location.href)));
      addEventListener("popstate", back);
      return () => removeEventListener("popstate", back);
    }
  }, []);
  const navigate: Navigate = (to, how = "push") => {
    if (host.kind === "browser") {
      history[how === "push" ? "pushState" : "replaceState"](null, "", href(to));
    }
    setRoute(to);
    scrollTo(0, 0);
  };
  return [route, navigate];
}
