/** A section's changes as a graph, a row each. */

import { type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useMemo, useRef } from "react";

import type { Concern } from "../api.generated";
import { host } from "../host";
import { tone } from "../words";
import { type Edge, layout, stackOf } from "./layout";
import type { HomeNode } from "./sections";

/** As dense as each host's own lists are. */
const ROW = host.kind === "editor" ? 24 : 34;
const RADIUS = 4;
/** Room left of the first column for its nodes. */
const LEFT = 12;
const CORNER = 7;

const middle = (row: number) => row * ROW + ROW / 2;

/** Out of the parent, down its lane, and across to the child. */
function path({ from, to, lane }: Edge, parentX: number, childX: number): string {
  const [top, bottom, x] = [middle(from), middle(to), LEFT + lane];
  const start =
    lane === parentX
      ? `M ${x} ${top + RADIUS}`
      : `M ${LEFT + parentX + RADIUS} ${top} H ${x - CORNER} Q ${x} ${top} ${x} ${top + CORNER}`;
  return `${start} V ${bottom - CORNER} Q ${x} ${bottom} ${x + CORNER} ${bottom} H ${LEFT + childX - RADIUS}`;
}

export function Graph(props: {
  /** Over the columns of `detail`. */
  labels: [string, string];
  nodes: HomeNode[];
  cursor: string | undefined;
  selected: Set<string>;
  detail(concern: Concern, about: boolean): ReactNode;
  onCursor(key: string): void;
  onOpen(key: string): void;
  onMenu(key: string, event: MouseEvent): void;
}) {
  const { nodes, cursor, selected } = props;
  const { rows, edges } = useMemo(() => layout(nodes), [nodes]);
  const stack = useMemo(() => (cursor === undefined ? new Set<string>() : stackOf(edges, cursor)), [edges, cursor]);
  const at = new Map(rows.map((row) => [row.node.key, row]));
  const current = useRef<HTMLLIElement>(null);
  useEffect(() => {
    void current.current?.scrollIntoView({ block: "nearest" });
  }, [cursor]);

  const lines = edges.map((edge) => ({
    edge,
    lit: stack.has(edge.parent) && stack.has(edge.child),
    d: path(edge, at.get(edge.parent)!.x, at.get(edge.child)!.x),
  }));
  const width = LEFT + Math.max(0, ...rows.map(({ clear }) => clear)) + LEFT;
  return (
    <>
      <div className="labels">
        <span className="name">Change</span>
        <span className="detail">{props.labels[0]}</span>
        <span className="owners">{props.labels[1]}</span>
        {/* As wide as a row's own. */}
        <button className="more" disabled aria-hidden>
          ⋯
        </button>
      </div>
      <div className="graph">
        <svg width={width} height={rows.length * ROW} aria-hidden>
          {/* Those lit last, to be over the lines they share a lane with. */}
          {lines
            .sort((a, b) => Number(a.lit) - Number(b.lit))
            .map(({ edge, lit, d }) => (
              <path key={`${edge.parent} ${edge.child}`} className={lit ? "lit" : undefined} d={d} />
            ))}
          {rows.map(({ node: { key, about, concern }, x }, row) => (
            <circle
              key={key}
              className={[
                about ? "about" : "context",
                (about && tone(concern)) || "",
                stack.has(key) ? "lit" : "",
              ].join(" ")}
              cx={LEFT + x}
              cy={middle(row)}
              r={RADIUS}
            />
          ))}
        </svg>
        <ul>
          {rows.map(({ node: { key, about, concern }, clear }) => (
            <li
              key={key}
              ref={key === cursor ? current : undefined}
              className={[
                about ? "about" : "context",
                key === cursor ? "cursor" : "",
                selected.has(key) ? "selected" : "",
              ].join(" ")}
              style={{ height: ROW, paddingLeft: LEFT + clear + LEFT }}
              onClick={() => props.onCursor(key)}
              onDoubleClick={() => props.onOpen(key)}
              onContextMenu={(event) => {
                event.preventDefault();
                props.onMenu(key, event);
              }}
            >
              <span className="name">
                <a
                  className="title"
                  role="link"
                  onClick={() => props.onOpen(key)}
                  onKeyDown={(event: KeyboardEvent) => event.key === "Enter" && props.onOpen(key)}
                >
                  {concern.title ?? concern.change}
                </a>
                {concern.land !== null && <span className="tag">as landed</span>}
                {concern.archived && concern.land === null && <span className="tag">archived</span>}
              </span>
              {props.detail(concern, about)}
              <button className="more" tabIndex={-1} aria-label="Actions" onClick={(event) => props.onMenu(key, event)}>
                ⋯
              </button>
            </li>
          ))}
        </ul>
      </div>
    </>
  );
}
