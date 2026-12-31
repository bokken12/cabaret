/** How one file differs, with the rest of its view a step away. */

import type { RefObject } from "react";

import type { ChangedFile, Diffed } from "../api.generated";
import type Drawn from "./Drawn";
import type { Cursor, Text } from "./Drawn";
import { KINDS, Name } from "./Files";

/** What there is to say of a diff without lines. */
function unchanged(file: ChangedFile, { before }: Text): string {
  switch (file.kind) {
    case "Added":
    case "Deleted":
      return "An empty file";
    case "Modified":
      return "Only its mode changed";
    case "Renamed":
      return "Moved as it was";
    case "Copied":
      return before === "" ? "An empty file" : "Copied as it was";
  }
}

function Empty({ children }: { children: string }) {
  return (
    <div className="empty">
      <h2>{children}</h2>
    </div>
  );
}

export function FileDiff(props: {
  path: string;
  line?: number;
  /** `null` when the view does not diff the file, or no longer does. */
  diffed: Diffed | null;
  drawn: typeof Drawn;
  /** Counted from one, among all of the view's files. */
  place?: { nth: number; of: number };
  split: boolean;
  cursor: RefObject<Cursor | null>;
  onSplit(): void;
  onUp(): void;
  onPrevious?(): void;
  onNext?(): void;
  /** Go to the file itself, at the cursor. */
  onFile?(): void;
  /** Mark it reviewed, where that is what the view is for. */
  onMark?(): void;
}) {
  const { path, line, diffed, drawn: Drawn, place, split, cursor, onPrevious, onNext, onFile, onMark } = props;
  const contents = diffed?.contents;
  const body = () => {
    switch (contents?.kind) {
      case undefined:
        return <Empty>{onMark === undefined ? "No longer changed" : "Nothing left to review here"}</Empty>;
      case "binary":
        return <Empty>A binary file</Empty>;
      case "large":
        return <Empty>Too large to show</Empty>;
      case "text":
        return contents.hunks === "" ? (
          <Empty>{unchanged(diffed!.file, contents)}</Empty>
        ) : (
          // Another file starts from its own top.
          <Drawn key={path} path={diffed!.file.path} text={contents} split={split} line={line} cursor={cursor} />
        );
    }
  };
  return (
    <main className="diff">
      <header>
        {diffed !== null && (
          <span className="kind" title={diffed.file.kind}>
            {KINDS[diffed.file.kind]}
          </span>
        )}
        <h1>{diffed === null ? path : <Name file={diffed.file} />}</h1>
        {place !== undefined && (
          <nav aria-label="Files">
            <button
              className="quiet"
              disabled={onPrevious === undefined}
              title="Previous file (^)"
              onClick={onPrevious}
            >
              ‹
            </button>
            <button className="quiet" title="All files (esc)" onClick={props.onUp}>
              {place.nth} of {place.of}
            </button>
            <button className="quiet" disabled={onNext === undefined} title="Next file ($)" onClick={onNext}>
              ›
            </button>
          </nav>
        )}
        {contents?.kind === "text" && (
          <button className="quiet" title="Unified or split (s)" onClick={props.onSplit}>
            {split ? "Unified" : "Split"}
          </button>
        )}
        {onFile !== undefined && contents?.kind === "text" && (
          <button className="quiet" title="Go to the file (↵)" onClick={onFile}>
            Open file
          </button>
        )}
        {onMark !== undefined && diffed !== null && (
          <button className="primary" title="Mark reviewed (!m)" onClick={onMark}>
            Mark reviewed
          </button>
        )}
      </header>
      {body()}
    </main>
  );
}
