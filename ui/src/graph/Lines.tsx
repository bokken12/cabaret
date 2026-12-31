/** The nodes of a graph and the lines between them, to go beside its rows. */

import { host } from "../host";
import type { Edge, GraphNode, Layout } from "./layout";

/** As dense as each host's own lists are. */
export const ROW = host.kind === "editor" ? 24 : 34;
const RADIUS = 4;
/** Room left of the first column for its nodes. */
const LEFT = 12;
const CORNER = 7;

const middle = (row: number) => row * ROW + ROW / 2;

/** How far in the words of a row start. */
export const indent = (clear: number) => LEFT + clear + LEFT;

/** Out of the parent, down its lane, and across to the child. */
function path({ from, to, lane }: Edge, parentX: number, childX: number): string {
  const [top, bottom, x] = [middle(from), middle(to), LEFT + lane];
  const start =
    lane === parentX
      ? `M ${x} ${top + RADIUS}`
      : `M ${LEFT + parentX + RADIUS} ${top} H ${x - CORNER} Q ${x} ${top} ${x} ${top + CORNER}`;
  return `${start} V ${bottom - CORNER} Q ${x} ${bottom} ${x + CORNER} ${bottom} H ${LEFT + childX - RADIUS}`;
}

export function Lines<N extends GraphNode>(props: {
  layout: Layout<N>;
  /** The nodes to pick out, with the lines between them. */
  lit: Set<string>;
  className(node: N): string;
}) {
  const { lit, className } = props;
  const { rows, edges } = props.layout;
  const at = new Map(rows.map((row) => [row.node.key, row]));
  const lines = edges.map((edge) => ({
    edge,
    lit: lit.has(edge.parent) && lit.has(edge.child),
    d: path(edge, at.get(edge.parent)!.x, at.get(edge.child)!.x),
  }));
  return (
    <svg width={indent(Math.max(0, ...rows.map(({ clear }) => clear)))} height={rows.length * ROW} aria-hidden>
      {/* Those lit last, to be over the lines they share a lane with. */}
      {lines
        .sort((a, b) => Number(a.lit) - Number(b.lit))
        .map(({ edge, lit, d }) => (
          <path key={`${edge.parent} ${edge.child}`} className={lit ? "lit" : undefined} d={d} />
        ))}
      {rows.map(({ node, x }, row) => (
        <circle
          key={node.key}
          className={`${className(node)} ${lit.has(node.key) ? "lit" : ""}`}
          cx={LEFT + x}
          cy={middle(row)}
          r={RADIUS}
        />
      ))}
    </svg>
  );
}
