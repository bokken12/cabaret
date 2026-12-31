/** The lines of a diff, drawn by `@pierre/diffs`, which nothing else is to know of. */

import { processFile } from "@pierre/diffs";
import { CodeView, type CodeViewHandle } from "@pierre/diffs/react";
import { type Ref, useEffect, useMemo, useRef } from "react";

import type { Contents, RepoPath } from "../api.generated";

export type Text = Extract<Contents, { kind: "text" }>;

export default function Drawn(props: {
  path: RepoPath;
  text: Text;
  split: boolean;
  /** One to show, of the after side. */
  line?: number;
  /** What scrolls. */
  scroller: Ref<HTMLDivElement>;
}) {
  const { path, text, split, line, scroller } = props;
  const view = useRef<CodeViewHandle<undefined, undefined>>(null);
  const items = useMemo(() => {
    const file = (contents: string) => ({ name: path, contents });
    // The core's hunks rather than its own, so that every frontend diffs alike. Named only
    // once parsed, as a path in a patch is read with git's quoting.
    const fileDiff = processFile(`--- file\n+++ file\n${text.hunks}`, {
      oldFile: file(text.before),
      newFile: file(text.after),
      isGitDiff: false,
      throwOnError: true,
    });
    return [{ id: path, type: "diff" as const, fileDiff: { ...fileDiff!, name: path } }];
  }, [path, text]);
  const options = useMemo(
    () => ({
      theme: { light: "pierre-light", dark: "pierre-dark" },
      diffStyle: split ? ("split" as const) : ("unified" as const),
      disableFileHeader: true,
      overflow: "wrap" as const,
      hunkSeparators: "line-info" as const,
    }),
    [split],
  );
  useEffect(() => {
    if (line !== undefined) {
      view.current!.scrollTo({ type: "line", id: path, lineNumber: line, side: "additions", align: "center" });
    }
  }, [path, line]);
  return (
    <CodeView
      ref={view}
      containerRef={scroller}
      className="drawn"
      items={items}
      options={options}
      selectedLines={
        line === undefined
          ? null
          : { id: path, range: { start: line, end: line, side: "additions", endSide: "additions" } }
      }
    />
  );
}
