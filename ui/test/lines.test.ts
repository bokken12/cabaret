import { processFile } from "@pierre/diffs";
import { expect, test } from "vitest";

import type { RepoPath } from "../src/api.generated";
import { besideFile, firstChange, type LineAt, lineFrom, moved, present, rows } from "../src/change/lines";

const before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
const after = "1\n2\n3\nfour\n4.5\n5\n6\n7\n9\n";
const diff = processFile("--- file\n+++ file\n@@ -1,9 +1,9 @@\n 1\n 2\n 3\n-4\n+four\n+4.5\n 5\n 6\n 7\n-8\n 9\n", {
  oldFile: { name: "file", contents: before },
  newFile: { name: "file", contents: after },
  throwOnError: true,
})!;
const [a, b] = ["a", "b"] as RepoPath[] as [RepoPath, RepoPath];
const drawn = (split: boolean) =>
  rows(a, diff, split)
    .map(({ deletions, additions }) => `${deletions ?? "."}|${additions ?? "."}`)
    .join(" ");
const shown = (at: LineAt | undefined) => at && `${at.path}${at.side === "deletions" ? "-" : "+"}${at.line}`;

test("changed lines are paired only side by side", () => {
  expect(drawn(false)).toMatchInlineSnapshot(`"1|1 2|2 3|3 4|. .|4 .|5 5|6 6|7 7|8 8|. 9|9"`);
  expect(drawn(true)).toMatchInlineSnapshot(`"1|1 2|2 3|3 4|4 .|5 5|6 6|7 7|8 8|. 9|9"`);
});

test("a cursor starts on the first change", () => {
  expect([false, true].map((split) => shown(firstChange(rows(a, diff, split))))).toEqual(["a-4", "a+4"]);
  expect(firstChange([])).toBeUndefined();
});

test("a cursor moves over every row and from file to file, and stops at the ends", () => {
  const lines = [...rows(a, diff, false), ...rows(b, diff, false)];
  let at = firstChange(lines)!;
  const seen = [at];
  for (const by of [1, 1, 1, -1, 5, 1, 1, -2, 99, -1, -99]) {
    at = moved(lines, at, by);
    seen.push(at);
  }
  expect(seen.map(shown).join(" ")).toMatchInlineSnapshot(`"a-4 a+4 a+5 a+6 a+5 a+9 b+1 b+2 a+9 b+9 b-8 a+1"`);
});

test("files are stepped between by their first changes", () => {
  const lines = [...rows(a, diff, false), ...rows(b, diff, false)];
  const at: LineAt = { path: a, side: "additions", line: 9 };
  expect([shown(besideFile(lines, at, 1)), shown(besideFile(lines, at, -1))]).toEqual(["b-4", undefined]);
});

test("a cursor on an unfolded line steps to the rows around it", () => {
  const lines = [a, b].flatMap((path) => [
    { path, changed: false, deletions: 1, additions: 1 },
    { path, changed: false, deletions: 9, additions: 9 },
  ]);
  const from = (line: number): LineAt => ({ path: a, side: "additions", line });
  expect([5, 12].map((line) => [-1, 1].map((by) => shown(moved(lines, from(line), by))))).toEqual([
    ["a+1", "a+9"],
    ["a+9", "b+1"],
  ]);
});

test("a line in view leads to the row there or next below, as it now is", () => {
  const lines = [...rows(a, diff, false), ...rows(b, diff, false)];
  const from = (path: RepoPath, side: LineAt["side"], line: number) => shown(lineFrom(lines, { path, side, line }));
  expect([from(a, "deletions", 1), from(b, "deletions", 4), from(b, "additions", 9)]).toEqual(["a+1", "b-4", "b+9"]);
  expect(from(a, "additions", 10)).toBeUndefined();
});

test("a line gone leads to what is now in its place", () => {
  const lines = [...rows(b, diff, false), ...rows(a, diff, false)];
  expect([4, 8].map((line) => present(lines, { path: a, side: "deletions", line }))).toEqual([4, 9]);
});
