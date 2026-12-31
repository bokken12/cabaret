import { expect, test } from "vitest";

import type { ChangedFile, ListedFile, RepoPath } from "../src/api.generated";
import { origin, tree } from "../src/change/tree";

const listed = (path: string, kind: "Added" | "Deleted" = "Added", added = 1): ListedFile => ({
  file: { kind, path: path as RepoPath },
  lines: { kind: "text", added, removed: 0 },
});

const drawn = (files: ListedFile[], folded: string[] = []) =>
  tree(files, new Set(folded))
    .map(({ name, depth, lines }) => `${"  ".repeat(depth)}${name} ${lines?.kind === "text" ? `+${lines.added}` : "-"}`)
    .join("\n");

const FILES = ["README.md", "src/only/deep/a.rs", "src/only/deep/b.rs", "src/main.rs", "docs/lone/page.md"];

test("only folders that branch have rows", () => {
  expect(drawn(FILES.map((path) => listed(path)))).toMatchInlineSnapshot(`
    "README.md +1
    src/ +3
      only/deep/ +2
        a.rs +1
        b.rs +1
      main.rs +1
    docs/lone/page.md +1"
  `);
});

test("a folded folder keeps its row and total", () => {
  expect(
    drawn(
      FILES.map((path) => listed(path)),
      ["src/only/deep/"],
    ),
  ).toMatchInlineSnapshot(`
    "README.md +1
    src/ +3
      only/deep/ +2
      main.rs +1
    docs/lone/page.md +1"
  `);
});

test("a file can give way to a folder", () => {
  expect(drawn([listed("a", "Deleted", 0), listed("a/b"), listed("a/c")])).toMatchInlineSnapshot(`
    "a +0
    a/ +2
      b +1
      c +1"
  `);
});

test("an origin is as short as says it", () => {
  const moved = (from: string, path: string) => origin({ kind: "Renamed", from, path } as ChangedFile);
  expect([moved("src/a.rs", "src/b.rs"), moved("a.rs", "src/a.rs")]).toMatchInlineSnapshot(`
    [
      "moved from a.rs",
      "moved from ./a.rs",
    ]
  `);
});
