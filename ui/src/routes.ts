/** The UI's pages, and moving between them. */

import { createContext, useContext, useEffect, useState } from "react";

import type { ChangeId, DiffView, RevisionId } from "./api.generated";
import { host } from "./host";

/** A change as it now is, or as the land that the commit `land` made left it. */
export type At = { change: ChangeId; land: RevisionId | null };

export type Tab = "overview" | DiffView;

export type Route = { kind: "home" } | ({ kind: "change"; tab: Tab } & At);

const TABS: Tab[] = ["overview", "diff", "review", "workspace"];
const CHANGES = "/changes/";

export function href(route: Route): string {
  if (route.kind === "home") {
    return "/";
  }
  const { change, land, tab } = route;
  // An id may hold slashes, which are not to be the path's own.
  const path = `${CHANGES}${encodeURIComponent(change)}${tab === "overview" ? "" : `/${tab}`}`;
  return land === null ? path : `${path}?land=${land}`;
}

/** The page at a URL, home for one that is of none. */
export function parse({ pathname, searchParams }: URL): Route {
  if (!pathname.startsWith(CHANGES)) {
    return { kind: "home" };
  }
  const [change = "", name = "overview"] = pathname.slice(CHANGES.length).split("/");
  const tab = TABS.find((tab) => tab === name);
  if (change === "" || tab === undefined) {
    return { kind: "home" };
  }
  const land = searchParams.get("land") as RevisionId | null;
  return { kind: "change", change: decodeURIComponent(change) as ChangeId, land, tab };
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
