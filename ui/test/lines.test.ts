import { processFile } from "@pierre/diffs";
import { expect, test } from "vitest";

import { firstChange, lineOf, moved, present, rows } from "../src/change/lines";

const before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
const after = "1\n2\n3\nfour\n4.5\n5\n6\n7\n9\n";
const diff = processFile("--- file\n+++ file\n@@ -1,9 +1,9 @@\n 1\n 2\n 3\n-4\n+four\n+4.5\n 5\n 6\n 7\n-8\n 9\n", {
  oldFile: { name: "file", contents: before },
  newFile: { name: "file", contents: after },
  throwOnError: true,
})!;
const drawn = (split: boolean) =>
  rows(diff, split)
    .map(({ deletions, additions }) => `${deletions ?? "."}|${additions ?? "."}`)
    .join(" ");

test("changed lines are paired only side by side", () => {
  expect(drawn(false)).toMatchInlineSnapshot(`"1|1 2|2 3|3 4|. .|4 .|5 5|6 6|7 7|8 8|. 9|9"`);
  expect(drawn(true)).toMatchInlineSnapshot(`"1|1 2|2 3|3 4|4 .|5 5|6 6|7 7|8 8|. 9|9"`);
});

test("a cursor moves over every row and stops at the ends", () => {
  const lines = rows(diff, false);
  let at = lineOf(lines[firstChange(lines)]!);
  const seen = [at];
  for (const by of [1, 1, 1, -1, 99, -1, -99]) {
    at = lineOf(moved(lines, at, by));
    seen.push(at);
  }
  expect(seen.map(({ side, line }) => `${side === "deletions" ? "-" : "+"}${line}`).join(" ")).toMatchInlineSnapshot(
    `"-4 +4 +5 +6 +5 +9 -8 +1"`,
  );
});

test("a cursor starts on the first change", () => {
  expect([false, true].map((split) => lineOf(rows(diff, split)[firstChange(rows(diff, split))]!))).toEqual([
    { side: "deletions", line: 4 },
    { side: "additions", line: 4 },
  ]);
});

test("a cursor on an unfolded line steps to the rows around it", () => {
  const lines = [
    { changed: false, deletions: 1, additions: 1 },
    { changed: false, deletions: 9, additions: 9 },
  ];
  const from = { side: "additions", line: 5 } as const;
  expect([moved(lines, from, -1).additions, moved(lines, from, 1).additions]).toEqual([1, 9]);
});

test("a line gone leads to what is now in its place", () => {
  const lines = rows(diff, false);
  expect([4, 8].map((line) => present(lines, { side: "deletions", line }))).toEqual([4, 9]);
});
