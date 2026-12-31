import { expect, test } from "vitest";

import type { ChangeId, OpenChange } from "../src/api.generated";
import { parentage } from "../src/create";

const id = (name: string) => name as ChangeId;
const change = (name: string, ...parents: string[]): OpenChange => ({
  change: id(name),
  title: null,
  owners: [],
  parents: parents.map(id),
});
const { settle, others } = parentage([
  change("main"),
  change("a", "main"),
  change("b", "main"),
  change("c", "a", "b"),
  change("d", "c"),
]);
const names = (open: OpenChange[]) => open.map(({ change }) => change).join(" ");

test("a parent makes its ancestors redundant", () => {
  expect(settle([id("main"), id("a"), id("b")])).toEqual(["a", "b"]);
  expect(settle([id("a"), id("d")])).toEqual(["d"]);
});

test("neither parents nor their ancestors are offered", () => {
  expect(names(others([id("main")]))).toBe("a b c d");
  expect(names(others([id("a")]))).toBe("b c d");
  expect(names(others([id("c")]))).toBe("d");
});
