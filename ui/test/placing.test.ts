import { expect, test } from "vitest";

import type { ChangeId, OpenChange } from "../src/api.generated";
import { placing } from "../src/create";

const id = (name: string) => name as ChangeId;
const change = (name: string, ...parents: string[]): OpenChange => ({
  change: id(name),
  title: null,
  parents: parents.map(id),
});
/** `c` is on both `a` and `b`, `d` on `c`. */
const places = placing([
  change("main"),
  change("a", "main"),
  change("b", "main"),
  change("c", "a", "b"),
  change("d", "c"),
]);
const names = (open: OpenChange[]) => open.map(({ change }) => change).join(" ");

test("a parent stands for what it is on", () => {
  expect(places.parents([id("main"), id("a"), id("b")])).toEqual(["a", "b"]);
  expect(places.children([id("d"), id("c")])).toEqual(["c"]);
});

test("only what makes no cycle is offered", () => {
  expect(names(places.otherParents([id("main")], [id("c")]))).toBe("a b");
  expect(names(places.otherChildren([id("a")], []))).toBe("b c d");
  expect(names(places.otherChildren([id("a")], [id("c")]))).toBe("b");
});

test("a change goes under others onto what they are on", () => {
  expect(places.between([id("c")])).toEqual(["a", "b"]);
  expect(places.between(places.children([id("a"), id("c")]))).toEqual(["main"]);
});
