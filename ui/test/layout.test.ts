import { expect, test } from "vitest";

import { type Edge, type GraphNode, layout, type Layout } from "../src/graph/layout";

/** Nodes as `child: parent parent`, a line each. */
function graph(text: string): GraphNode[] {
  return text
    .trim()
    .split("\n")
    .map((line) => {
      const [key, parents] = line.split(":").map((part) => part.trim());
      return { key: key!, parents: parents!.split(" ").filter((parent) => parent !== "") };
    });
}

/** The graph in characters, two to a lane's width or so: enough to see every line. */
function drawn({ rows, edges }: Layout<GraphNode>): string {
  const stops = [...new Set([...rows.map(({ x }) => x), ...edges.map(({ lane }) => lane)])].sort((a, b) => a - b);
  const column = (x: number) => 2 * stops.indexOf(x);
  const UP = 1,
    DOWN = 2,
    LEFT = 4,
    RIGHT = 8;
  const cells = rows.map(() => [] as number[]);
  const add = (row: number, at: number, arms: number) => {
    cells[row]![at] = (cells[row]![at] ?? 0) | arms;
  };
  const across = (row: number, from: number, to: number) => {
    for (let at = from; at < to; at++) {
      add(row, at, RIGHT);
      add(row, at + 1, LEFT);
    }
  };
  const xs = new Map(rows.map(({ node, x }) => [node.key, x]));
  for (const { parent, child, from, to, lane } of edges) {
    across(from, column(xs.get(parent)!), column(lane));
    for (let row = from; row < to; row++) {
      add(row, column(lane), DOWN);
      add(row + 1, column(lane), UP);
    }
    across(to, column(lane), column(xs.get(child)!));
  }
  const glyphs = " ╵╷│╴╯╮┤╶╰╭├─┴┬┼";
  return rows
    .map(({ node, x }, row) => {
      const line = Array.from(cells[row]!, (arms) => glyphs[arms ?? 0]);
      line[column(x)] = "○";
      return `${Array.from(line, (glyph) => glyph ?? " ").join("")} ${node.key}\n`;
    })
    .join("");
}

const check = (text: string) => expect("\n" + drawn(layout(graph(text))));

test("a stack is a staircase, and separate stacks follow one another", () => {
  check(`
    a:
    b: a
    c: b
    alone:
    d: b`).toMatchInlineSnapshot(`
      "
      ○ a
      ╰─○ b
        ├─○ c
        ╰─○ d
      ○ alone
      "
    `);
});

test("a diamond closes", () => {
  check(`
    core:
    api: core
    ui: core
    both: api ui`).toMatchInlineSnapshot(`
      "
      ○ core
      ├─○─╮ api
      ╰─○ │ ui
        ╰─┴─○ both
      "
    `);
});

test("an integration of two stacks", () => {
  check(`
    a1:
    a2: a1
    a3: a2
    b1:
    b2: b1
    b3: b2
    both: a3 b3`).toMatchInlineSnapshot(`
      "
      ○ a1
      ╰─○ a2
        ╰─○─╮ a3
      ○     │ b1
      ╰─○   │ b2
        ╰─○ │ b3
          ╰─┴─○ both
      "
    `);
});

test("a release on pairwise integrations", () => {
  check(`
    a:
    b:
    c:
    ab: a b
    ac: a c
    bc: b c
    release: ab ac bc`).toMatchInlineSnapshot(`
      "
      ○───╮ a
      ○─╮ │ b
        ├─┼─○─╮ ab
      ○ │ │   │ c
      ├─┼─┴─○─┼─╮ ac
      ╰─┴───○ │ │ bc
            ╰─┴─┴─○ release
      "
    `);
});

test("a parent that is also a grandparent", () => {
  check(`
    base:
    mid: base
    top: base mid`).toMatchInlineSnapshot(`
      "
      ○ base
      ├─○ mid
      ╰─┴─○ top
      "
    `);
});

test("a dense thicket", () => {
  check(`
    c0:
    c1: c0
    c2: c0
    c3:
    c4: c0 c1 c3
    c5: c0 c4
    c6: c1 c3
    c7: c1 c2
    c8:
    c9: c0 c4 c6`).toMatchInlineSnapshot(`
      "
      ○─╮ c0
        ├─○─╮ c1
        ├─○ │ c2
        │ ╰─┼─○ c7
      ○ │   │ c3
      ├─┼───┼─○─╮ c4
      │ ├───┼───┼─○ c5
      ╰─┼───┴─○ │ c6
        ╰─────┴─┴─○ c9
      ○ c8
      "
    `);
});

test("a cycle is refused", () => {
  expect(() => layout(graph("a: b\nb: a"))).toThrow("a cycle");
});

/** Numbers below the one asked for, the same each time for a `seed`. */
function choices(seed: number): (below: number) => number {
  let state = seed + 1;
  return (below) => {
    state = Math.imul(state ^ (state >>> 15), 0x2c1b3c6d) + 0x9e3779b9;
    return ((state ^ (state >>> 13)) >>> 0) % below;
  };
}

function random(seed: number): GraphNode[] {
  const pick = choices(seed);
  const size = 1 + pick(16);
  const nodes = Array.from({ length: size }, (_, at) => ({
    key: `c${at}`,
    parents: Array.from({ length: at }, (_, parent) => `c${parent}`).filter(() => pick(at) < 1 + pick(3)),
  }));
  // Given in no helpful order.
  return nodes
    .map((node) => ({ node, by: pick(1000) }))
    .sort((a, b) => a.by - b.by)
    .map(({ node }) => node);
}

test("every line can be followed, whatever the graph", () => {
  for (let seed = 0; seed < 3000; seed++) {
    const nodes = random(seed);
    const { rows, edges } = layout(nodes);
    const at = new Map(rows.map((row, index) => [row.node.key, { ...row, index }]));
    expect(rows.map(({ node }) => node.key).sort(), `seed ${seed}`).toEqual(nodes.map(({ key }) => key).sort());
    expect(edges.length).toBe(nodes.reduce((sum, { parents }) => sum + parents.length, 0));

    const reach = new Map<string, Edge>();
    for (const edge of edges) {
      const [parent, child] = [at.get(edge.parent)!, at.get(edge.child)!];
      const faults = [
        !(edge.from === parent.index && edge.to === child.index && edge.from < edge.to) && "runs upwards",
        !(parent.x <= edge.lane && edge.lane < child.x) && "turns back",
        rows.slice(edge.from + 1, edge.to).some(({ x }) => x === edge.lane) && "passes through another change",
        rows.slice(edge.from, edge.to + 1).some(({ clear }) => clear < edge.lane) && "runs under a title",
      ].filter((fault) => fault !== false);
      expect(faults, `seed ${seed}: ${edge.parent} to ${edge.child}`).toEqual([]);
      if (edge.to > (reach.get(edge.parent)?.to ?? 0)) {
        reach.set(edge.parent, edge);
      }
    }
    const trunks = [...reach.values()];
    const shared = trunks.filter((a) =>
      trunks.some((b) => a !== b && a.lane === b.lane && a.from <= b.to && b.from <= a.to),
    );
    // One may end on the row where the next starts only if that is the same change's, which it never is.
    expect(shared, `seed ${seed}: lines sharing a lane`).toEqual([]);
  }
});
