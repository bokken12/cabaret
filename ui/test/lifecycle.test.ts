import { expect, test } from "vitest";

import type { ChangeId, Detail, Identity, Reviewer, Reviewing, RevisionId } from "../src/api.generated";
import { lifecycle, standings } from "../src/change/lifecycle";

const reviewer = (who: string, facts: Partial<Reviewer>): Reviewer => ({
  who: who as Identity,
  owner: true,
  endorsed: false,
  files: 3,
  left: 0,
  blocks: (facts.left ?? 0) > 0,
  ...facts,
});

const change = (reviewing: Reviewing, reviewers: Reviewer[], landed: string | null = null): Detail => ({
  viewer: "alice" as Identity,
  synced: { kind: "alone" },
  trunk: "main" as ChangeId,
  change: "change" as ChangeId,
  land: null,
  title: null,
  description: null,
  archived: landed !== null,
  landed: landed as RevisionId | null,
  permanent: false,
  reviewing,
  parents: [{ id: "main" as ChangeId, title: null }],
  tip: "tip" as RevisionId,
  bases: [],
  reviewers,
  files: 3,
  left: 0,
  lands: { latest: [], earlier: false },
  now: null,
});

const told = (detail: Detail) =>
  [
    lifecycle(detail)
      .map(({ name, state, note }) => `${name}: ${state}${note === "" ? "" : ` (${note})`}`)
      .join(", "),
    ...standings(detail).map(({ who, state }) => `${who} ${state}`),
  ].join("\n");

const alice = reviewer("alice", { endorsed: true });
const bob = reviewer("bob", { left: 2 });
const carol = reviewer("carol", { owner: false, files: 1, left: 1 });
const dana = reviewer("dana", { owner: false, files: 1 });

test("a draft asks nobody", () => {
  expect(told(change("none", [alice, bob, carol]))).toMatchInlineSnapshot(`
    "Draft: current, Owners: ahead (alice, bob), Everyone: ahead (1 more reviewer), Land: ahead (into main)
    bob unasked
    alice done
    carol unasked"
  `);
});

test("owners are waited on before others are asked", () => {
  expect(told(change("owners", [alice, bob, carol]))).toMatchInlineSnapshot(`
    "Draft: done, Owners: current (1 of 2 endorsed), Everyone: ahead (1 more reviewer), Land: ahead (into main)
    bob waiting
    alice done
    carol unasked"
  `);
});

test("owners who are not done stay so once everyone is asked", () => {
  expect(told(change("all", [alice, bob, dana, carol]))).toMatchInlineSnapshot(`
    "Draft: done, Owners: unfinished (1 of 2 endorsed), Everyone: current (1 more reviewer), Land: ahead (into main)
    bob waiting
    alice done
    carol waiting
    dana done"
  `);
});

test("review left at a land is still waited on", () => {
  expect(told(change("owners", [alice, carol], "commit"))).toMatchInlineSnapshot(`
    "Draft: done, Owners: done (1 of 1 endorsed), Everyone: unfinished (1 more reviewer), Landed: done
    alice done
    carol waiting"
  `);
});
