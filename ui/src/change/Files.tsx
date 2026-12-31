/** The files of one of a change's views, within their folders. */

import { useEffect, useRef } from "react";

import type { ChangedFile } from "../api.generated";
import { count } from "../words";
import { origin, type TreeRow } from "./tree";

export const KINDS: Record<ChangedFile["kind"], string> = {
  Added: "A",
  Deleted: "D",
  Modified: "M",
  Renamed: "R",
  Copied: "C",
};

function Path({ path }: { path: string }) {
  const name = path.lastIndexOf("/") + 1;
  return (
    <>
      <span className="folder">{path.slice(0, name)}</span>
      {path.slice(name)}
    </>
  );
}

/** Where a file is, and where it came from. */
export function Name({ file }: { file: ChangedFile }) {
  return (
    <>
      {"from" in file && (
        <span className="folder">
          {file.from}
          {" → "}
        </span>
      )}
      <Path path={file.path} />
    </>
  );
}

export function Files(props: {
  rows: TreeRow[];
  /** Left out where the page's keys are for something else. */
  cursor?: string;
  selected?: string[];
  onCursor?(key: string): void;
  onOpen(file: ChangedFile): void;
  onFold(folder: string): void;
  /** What may be done to some of them. */
  acts?: { sign: string; label: string; run(files: ChangedFile[]): void }[];
}) {
  const { rows, cursor, selected = [], onOpen, onFold, acts = [] } = props;
  const current = useRef<HTMLLIElement>(null);
  useEffect(() => {
    void current.current?.scrollIntoView({ block: "nearest" });
  }, [cursor]);
  return (
    <ul className="files">
      {rows.map((row) => {
        const { key, name, depth, lines } = row;
        const from = row.kind === "file" ? origin(row.file) : undefined;
        const open = () => (row.kind === "file" ? onOpen(row.file) : onFold(key));
        return (
          <li
            key={key}
            ref={key === cursor ? current : undefined}
            className={`${key === cursor ? "cursor" : ""} ${selected.includes(key) ? "selected" : ""}`}
            style={{ paddingLeft: `${0.6 + depth * 1.3}rem` }}
            onClick={() => props.onCursor?.(key)}
            onDoubleClick={() => row.kind === "file" && onOpen(row.file)}
          >
            {row.kind === "file" ? (
              <span className="kind" title={row.file.kind}>
                {KINDS[row.file.kind]}
              </span>
            ) : (
              <span className="kind">{row.folded ? "▸" : "▾"}</span>
            )}
            <a
              className={`title ${row.kind === "folder" ? "folder" : ""}`}
              role={row.kind === "file" ? "link" : "button"}
              aria-expanded={row.kind === "folder" ? !row.folded : undefined}
              onClick={open}
            >
              {name}
              {from !== undefined && <span className="origin">{from}</span>}
            </a>
            {row.kind === "folder" && row.folded && <span className="lines">{count(row.files.length, "file")}</span>}
            {lines?.kind === "text" && (
              <span className="lines">
                {lines.added > 0 && <span className="added">+{lines.added}</span>}
                {lines.removed > 0 && <span className="removed">−{lines.removed}</span>}
              </span>
            )}
            {lines?.kind === "binary" && <span className="lines">binary</span>}
            {acts.map(({ sign, label, run }) => (
              <button
                key={label}
                className="more"
                tabIndex={-1}
                title={label}
                onClick={() => run(row.kind === "file" ? [row.file] : row.files)}
              >
                {sign}
              </button>
            ))}
          </li>
        );
      })}
    </ul>
  );
}
