/** The files of one of a change's views, a row each. */

import { useEffect, useRef } from "react";

import type { ChangedFile, ListedFile } from "../api.generated";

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
  files: ListedFile[];
  /** Left out where the page's keys are for something else. */
  cursor?: string;
  selected?: string[];
  onCursor?(path: string): void;
  onOpen(file: ChangedFile): void;
  /** Mark one reviewed, where that is what the list is for. */
  onMark?(file: ChangedFile): void;
}) {
  const { files, cursor, selected = [], onMark } = props;
  const current = useRef<HTMLLIElement>(null);
  useEffect(() => {
    void current.current?.scrollIntoView({ block: "nearest" });
  }, [cursor]);
  return (
    <ul className="files">
      {files.map(({ file, lines }) => (
        <li
          key={file.path}
          ref={file.path === cursor ? current : undefined}
          className={`${file.path === cursor ? "cursor" : ""} ${selected.includes(file.path) ? "selected" : ""}`}
          onClick={() => props.onCursor?.(file.path)}
          onDoubleClick={() => props.onOpen(file)}
        >
          <span className="kind" title={file.kind}>
            {KINDS[file.kind]}
          </span>
          <a className="title" role="link" onClick={() => props.onOpen(file)}>
            <Name file={file} />
          </a>
          {lines?.kind === "text" && (
            <span className="lines">
              {lines.added > 0 && <span className="added">+{lines.added}</span>}
              {lines.removed > 0 && <span className="removed">−{lines.removed}</span>}
            </span>
          )}
          {lines?.kind === "binary" && <span className="lines">binary</span>}
          {onMark !== undefined && (
            <button className="more" tabIndex={-1} title="Mark reviewed (!m)" onClick={() => onMark(file)}>
              ✓
            </button>
          )}
        </li>
      ))}
    </ul>
  );
}
