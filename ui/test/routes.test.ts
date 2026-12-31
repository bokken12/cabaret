import { expect, test } from "vitest";

import type { ChangeId, RepoPath, RevisionId } from "../src/api.generated";
import { href, parse, type Route } from "../src/routes";

const change = "wip/50% faster" as ChangeId;

test.each<[Route, string]>([
  [{ kind: "home" }, "/"],
  [{ kind: "change", change, land: null, tab: "overview" }, "/changes/wip%2F50%25%20faster"],
  [
    { kind: "change", change, land: "5ba0304f" as RevisionId, tab: "review" },
    "/changes/wip%2F50%25%20faster/review?land=5ba0304f",
  ],
  [
    {
      kind: "change",
      change,
      land: null,
      tab: "diff",
      file: { path: "src/what? 100%/#1 [a].rs" as RepoPath, line: 12 },
    },
    "/changes/wip%2F50%25%20faster/diff/src/what%3F%20100%25/%231%20%5Ba%5D.rs?line=12",
  ],
  [
    {
      kind: "change",
      change,
      land: null,
      tab: "review",
      file: { path: "a.rs" as RepoPath },
      others: ["b & c.rs", "d/e.rs"] as RepoPath[],
    },
    "/changes/wip%2F50%25%20faster/review/a.rs?with=b+%26+c.rs&with=d%2Fe.rs",
  ],
])("%o is at %s", (route, at) => {
  expect(href(route)).toBe(at);
  expect(parse(new URL(at, "http://localhost"))).toEqual(route);
});
