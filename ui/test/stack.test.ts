import { expect, test } from "vitest";

import type { ChangeId, Identity, OpenChange } from "../src/api.generated";
import { type Limits, relatives, stack } from "../src/change/stack";
import { layout } from "../src/graph/layout";
import { detail } from "./detail";

const open = (change: string, parents: string[], owner = "bob"): OpenChange => ({
  change: change as ChangeId,
  title: null,
  parents: parents as ChangeId[],
  owners: [owner as Identity],
});

/** The rows shown for `change`, set in by depth, with how many there are of each relative. */
function shown(change: string, changes: OpenChange[], limits: Limits): string {
  const of = changes.find((each) => each.change === change)!;
  const parents = of.parents.map((id) => ({ id, title: null }));
  const related = relatives(detail({ change: of.change, parents }), changes);
  const { rows } = layout(stack(of.change, related, limits));
  return [
    ...rows.map(({ node, depth }) => "  ".repeat(depth) + node.key),
    `of ${related.ancestors.length} and ${related.descendants.length}`,
  ].join("\n");
}

const chain = [open("main", []), ...["a", "b", "c", "d", "e"].map((id, at, all) => open(id, [all[at - 1] ?? "main"]))];

test("the nearest are shown, both ways", () => {
  expect(shown("c", chain, { ancestors: 2, descendants: 1 })).toMatchInlineSnapshot(`
    "a
      b
        c
          d
    of 3 and 2"
  `);
});

test("a trunk shows some children, the viewer's own first", () => {
  const many = Array.from({ length: 2000 }, (_, at) => open(`x${at}`, ["main"]));
  const changes = [open("main", []), ...many, open("yours", ["main"], "alice"), open("grandchild", ["yours"])];
  expect(shown("main", changes, { ancestors: 2, descendants: 3 })).toMatchInlineSnapshot(`
    "main
      x0
      x1
      yours
    of 0 and 2002"
  `);
});

test("a change between two others is reached once", () => {
  const diamond = [open("main", []), open("l", ["main"]), open("r", ["main"]), open("both", ["l", "r"])];
  expect(shown("main", diamond, { ancestors: 9, descendants: 9 })).toMatchInlineSnapshot(`
    "main
      l
      r
        both
    of 0 and 3"
  `);
});

test("a change and its parent read either side of trading places are still laid out", () => {
  const before = [open("main", []), open("a", ["main"]), open("b", ["a"])];
  const now = detail({ change: "a" as ChangeId, parents: [{ id: "b" as ChangeId, title: null }] });
  const related = relatives(now, before);
  const { rows } = layout(stack(now.change, related, { ancestors: 9, descendants: 9 }));
  expect(rows.map(({ node }) => node.key)).toEqual(["b", "a"]);
});
