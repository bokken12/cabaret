/** Laying out changes as a graph: a row each, set in by depth, with a line to every parent. */

export type GraphNode = { key: string; parents: string[] };

export type Placed<N> = {
  node: N;
  depth: number;
  x: number;
  /** Where nothing is drawn on its row any more, so that words may start. */
  clear: number;
};

/** A line from a parent's row down `lane`, then across into the child's. */
export type Edge = { parent: string; child: string; from: number; to: number; lane: number };

export type Layout<N> = { rows: Placed<N>[]; edges: Edge[] };

/** From a column to the first lane beside it, and from the last of those to the next column. */
const MARGIN = 10;
/** Between lanes. */
const LANE = 8;

/** `nodes` with every parent above its children, and each stack kept together, siblings and roots as `nodes` has them. */
function ordered<N extends GraphNode>(nodes: N[]): N[] {
  const children = Map.groupBy(
    nodes.flatMap((node) => node.parents.map((parent) => ({ parent, node }))),
    ({ parent }) => parent,
  );
  const placed = new Set<string>();
  const rows: N[] = [];
  const place = (node: N) => {
    placed.add(node.key);
    rows.push(node);
    for (const { node: child } of children.get(node.key) ?? []) {
      if (!placed.has(child.key) && child.parents.every((parent) => placed.has(parent))) {
        place(child);
      }
    }
  };
  for (const node of nodes) {
    if (node.parents.length === 0) {
      place(node);
    }
  }
  if (rows.length !== nodes.length) {
    const left = nodes.filter(({ key }) => !placed.has(key)).map(({ key }) => key);
    throw new Error(`a cycle, or a parent that is no node, keeps these from being placed: ${left.join(", ")}`);
  }
  return rows;
}

/** The row a parent's line starts on, and the last it reaches. */
type Trunk = { from: number; to: number; depth: number };

/**
 * Every parent has one line down that all its children turn off. It runs in the gap between the
 * parent's column and the next, which all of its children are beyond, so it always has room: straight
 * below the parent where no other node is in the way, and otherwise in a lane beside the column.
 */
export function layout<N extends GraphNode>(nodes: N[]): Layout<N> {
  const order = ordered(nodes);
  const row = new Map(order.map(({ key }, at) => [key, at]));
  const depths: number[] = [];
  const trunks = new Map<number, Trunk>();
  for (const [at, { parents }] of order.entries()) {
    const above = parents.map((parent) => row.get(parent)!);
    depths.push(Math.max(-1, ...above.map((parent) => depths[parent]!)) + 1);
    for (const from of above) {
      trunks.set(from, { from, to: at, depth: depths[from]! });
    }
  }

  // Lane 0 is the column itself.
  const lanes = new Map<Trunk, number>();
  const taken: Trunk[][][] = [];
  // Those reaching furthest go leftmost, where the others need not cross them to turn off.
  for (const trunk of [...trunks.values()].sort((a, b) => b.to - a.to || a.from - b.from)) {
    const gap = (taken[trunk.depth] ??= []);
    const blocked = depths.slice(trunk.from + 1, trunk.to).includes(trunk.depth);
    const overlaps = (other: Trunk) => other.from <= trunk.to && trunk.from <= other.to;
    let lane = blocked ? 1 : 0;
    while (lane > 0 && gap[lane]?.some(overlaps)) {
      lane += 1;
    }
    (gap[lane] ??= []).push(trunk);
    lanes.set(trunk, lane);
  }

  const columns = [0];
  for (let depth = 0; depth < Math.max(0, ...depths); depth++) {
    const beside = Math.max(1, (taken[depth]?.length ?? 1) - 1);
    columns.push(columns[depth]! + 2 * MARGIN + (beside - 1) * LANE);
  }
  const laneX = (trunk: Trunk) => {
    const lane = lanes.get(trunk)!;
    return columns[trunk.depth]! + (lane === 0 ? 0 : MARGIN + (lane - 1) * LANE);
  };

  const rows = order.map((node, at) => {
    const passing = [...trunks.values()].filter(({ from, to }) => from <= at && at <= to).map(laneX);
    const x = columns[depths[at]!]!;
    return { node, depth: depths[at]!, x, clear: Math.max(x, ...passing) };
  });
  const edges = order.flatMap((child, to) =>
    child.parents.map((parent) => {
      const from = row.get(parent)!;
      return { parent, child: child.key, from, to, lane: laneX(trunks.get(from)!) };
    }),
  );
  return { rows, edges };
}

/** Everything `key` is on or that is on it, itself included. */
export function stackOf(edges: Edge[], key: string): Set<string> {
  const reach = (from: "parent" | "child", to: "parent" | "child") => {
    const found = new Set([key]);
    // A set visits what is added while it is gone through.
    for (const at of found) {
      for (const edge of edges) {
        if (edge[from] === at) {
          found.add(edge[to]);
        }
      }
    }
    return found;
  };
  return reach("parent", "child").union(reach("child", "parent"));
}
