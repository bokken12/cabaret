/** How files differ, one with the rest of its view a step away, or several together. */

import type { RefObject } from "react";

import type { ChangedFile, Contents, Diffed, DiffedFile, RepoPath } from "../api.generated";
import type { FileAt } from "../routes";
import { count } from "../words";
import type Drawn from "./Drawn";
import type { Cursor } from "./Drawn";
import { KINDS, Name } from "./Files";

/** What there is to say of a diff without lines. */
function unchanged(file: ChangedFile, { before }: Extract<Contents, { kind: "text" }>): string {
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

/** Why no lines are shown of a file, if none are. */
function lineless({ file, contents }: DiffedFile): string | undefined {
  switch (contents.kind) {
    case "binary":
      return "A binary file";
    case "large":
      return "Too large to show";
    case "text":
      return contents.hunks === "" ? unchanged(file, contents) : undefined;
  }
}

function Empty({ children }: { children: string }) {
  return (
    <div className="empty">
      <h2>{children}</h2>
    </div>
  );
}

function Kind({ file }: { file: ChangedFile }) {
  return (
    <span className="kind" title={file.kind}>
      {KINDS[file.kind]}
    </span>
  );
}

function Heading({ of }: { of: DiffedFile }) {
  const why = lineless(of);
  return (
    <div className="file">
      <Kind file={of.file} />
      <h2>
        <Name file={of.file} />
      </h2>
      {why !== undefined && <span className="note">{why}</span>}
    </div>
  );
}

const heading = (file: DiffedFile) => <Heading of={file} />;

export function FileDiff(props: {
  file: FileAt;
  others: RepoPath[];
  /** Without those of the files that the view does not diff, or no longer does. */
  diffed: Diffed;
  drawn: typeof Drawn;
  /** Counted from one, among all of the view's files, for one alone. */
  place?: { nth: number; of: number };
  split: boolean;
  cursor: RefObject<Cursor | null>;
  onSplit(): void;
  onUp(): void;
  onPrevious?(): void;
  onNext?(): void;
  /** Go to the file itself, at the cursor. */
  onFile?(): void;
  /** Mark what is shown reviewed, where that is what the view is for. */
  onMark?(): void;
}) {
  const { file, others, diffed, drawn: Drawn, place, split, cursor, onPrevious, onNext, onFile, onMark } = props;
  const { files } = diffed;
  const together = others.length > 0;
  const [first] = files;
  const why = !together && first !== undefined ? lineless(first) : undefined;
  const lines = files.some((file) => lineless(file) === undefined);
  return (
    <main className="diff">
      <header>
        {!together && first !== undefined && <Kind file={first.file} />}
        <h1>
          {together ? (
            count(files.length || others.length + 1, "file")
          ) : first === undefined ? (
            file.path
          ) : (
            <Name file={first.file} />
          )}
        </h1>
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
        {lines && (
          <button className="quiet" title="Unified or split (s)" onClick={props.onSplit}>
            {split ? "Unified" : "Split"}
          </button>
        )}
        {onFile !== undefined && lines && (
          <button className="quiet" title="Go to the file (↵)" onClick={onFile}>
            Open file
          </button>
        )}
        {onMark !== undefined && files.length > 0 && (
          <button className="primary" title="Mark reviewed (!m)" onClick={onMark}>
            {together ? `Mark ${count(files.length, "file")} reviewed` : "Mark reviewed"}
          </button>
        )}
      </header>
      {files.length === 0 ? (
        <Empty>{onMark === undefined ? "No longer changed" : "Nothing left to review here"}</Empty>
      ) : why !== undefined ? (
        <Empty>{why}</Empty>
      ) : (
        <Drawn
          // Others start from their own top.
          key={[file.path, ...others].join("\n")}
          files={files}
          split={split}
          line={file.line}
          cursor={cursor}
          heading={together ? heading : undefined}
        />
      )}
    </main>
  );
}
