/** A section's changes as a graph, a row each. */

import { type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useMemo, useRef } from "react";

import type { Concern } from "../api.generated";
import { layout, stackOf } from "../graph/layout";
import { indent, Lines, ROW } from "../graph/Lines";
import { tone } from "../words";
import type { HomeNode } from "./sections";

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
  const placed = useMemo(() => layout(nodes), [nodes]);
  const stack = useMemo(
    () => (cursor === undefined ? new Set<string>() : stackOf(placed.edges, cursor)),
    [placed, cursor],
  );
  const current = useRef<HTMLLIElement>(null);
  useEffect(() => {
    void current.current?.scrollIntoView({ block: "nearest" });
  }, [cursor]);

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
        <Lines
          layout={placed}
          lit={stack}
          className={({ about, concern }) => (about ? `about ${tone(concern) ?? ""}` : "context")}
        />
        <ul>
          {placed.rows.map(({ node: { key, about, concern }, clear }) => (
            <li
              key={key}
              ref={key === cursor ? current : undefined}
              className={[
                about ? "about" : "context",
                key === cursor ? "cursor" : "",
                selected.has(key) ? "selected" : "",
              ].join(" ")}
              style={{ height: ROW, paddingLeft: indent(clear) }}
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
