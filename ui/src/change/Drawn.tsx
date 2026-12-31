/** The lines of a diff, drawn by `@pierre/diffs`, which only this and its rows are to know of. */

import { processFile } from "@pierre/diffs";
import { CodeView, type CodeViewHandle } from "@pierre/diffs/react";
import { type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";

import type { Contents, RepoPath } from "../api.generated";
import { firstChange, type LineAt, lineOf, moved, present, rows } from "./lines";

export type Text = Extract<Contents, { kind: "text" }>;

export type Cursor = {
  /** Move by some lines, or beyond either end to it. */
  move(by: number): void;
  /** Move by most of what is in view. */
  page(direction: 1 | -1): void;
  /** The line of the file as it now is that the cursor is on. */
  line(): number;
  /** Ask for text to find. */
  find(): void;
};

const LINE_HEIGHT = 20;

export default function Drawn(props: {
  path: RepoPath;
  text: Text;
  split: boolean;
  /** One to start on, of the after side. */
  line?: number;
  cursor: Ref<Cursor>;
}) {
  const { path, text, split, line } = props;
  const view = useRef<CodeViewHandle<undefined, undefined>>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const fileDiff = useMemo(() => {
    const file = (contents: string) => ({ name: path, contents });
    // The core's hunks rather than its own, so that every frontend diffs alike. Named only
    // once parsed, as a path in a patch is read with git's quoting.
    const parsed = processFile(`--- file\n+++ file\n${text.hunks}`, {
      oldFile: file(text.before),
      newFile: file(text.after),
      isGitDiff: false,
      throwOnError: true,
    });
    return { ...parsed!, name: path };
  }, [path, text]);
  const items = useMemo(() => [{ id: path, type: "diff" as const, fileDiff }], [path, fileDiff]);
  const lines = useMemo(() => rows(fileDiff, split), [fileDiff, split]);
  const [at, setAt] = useState<LineAt>(() =>
    line === undefined ? lineOf(lines[firstChange(lines)]!) : { side: "additions", line },
  );
  const options = useMemo(
    () => ({
      theme: { light: "pierre-light", dark: "pierre-dark" },
      diffStyle: split ? ("split" as const) : ("unified" as const),
      disableFileHeader: true,
      overflow: "wrap" as const,
      hunkSeparators: "line-info" as const,
      itemMetrics: { lineHeight: LINE_HEIGHT },
      onLineClick: (clicked: { lineNumber: number; annotationSide?: LineAt["side"] }) =>
        setAt({ side: clicked.annotationSide ?? "additions", line: clicked.lineNumber }),
    }),
    [split],
  );
  const show = ({ side, line }: LineAt, align: "nearest" | "center") =>
    view.current!.scrollTo({ type: "line", id: path, lineNumber: line, side, align, offset: 2 * LINE_HEIGHT });
  const move = (by: number) => {
    const to = lineOf(moved(lines, at, by));
    setAt(to);
    show(to, "nearest");
  };
  useImperativeHandle(props.cursor, () => ({
    move,
    page: (direction) => move(direction * Math.max(1, Math.floor(scroller.current!.clientHeight / LINE_HEIGHT) - 4)),
    line: () => present(lines, at),
    find: () => view.current!.openSearch({ mode: "find" }),
  }));
  useEffect(() => {
    if (line !== undefined) {
      show({ side: "additions", line }, "center");
    }
    // Where to start, whatever moves after.
  }, []);
  return (
    <CodeView
      ref={view}
      containerRef={scroller}
      className="drawn"
      items={items}
      options={options}
      selectedLines={{ id: path, range: { start: at.line, end: at.line, side: at.side, endSide: at.side } }}
    />
  );
}
