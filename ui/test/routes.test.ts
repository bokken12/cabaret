import { expect, test } from "vitest";

import type { ChangeId, RevisionId } from "../src/api.generated";
import { href, parse, type Route } from "../src/routes";

const change = "wip/50% faster" as ChangeId;

test.each<[Route, string]>([
  [{ kind: "home" }, "/"],
  [{ kind: "change", change, land: null, tab: "overview" }, "/changes/wip%2F50%25%20faster"],
  [
    { kind: "change", change, land: "5ba0304f" as RevisionId, tab: "review" },
    "/changes/wip%2F50%25%20faster/review?land=5ba0304f",
  ],
])("%o is at %s", (route, at) => {
  expect(href(route)).toBe(at);
  expect(parse(new URL(at, "http://localhost"))).toEqual(route);
});
