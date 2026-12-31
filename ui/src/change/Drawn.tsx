/** The lines of diffs, drawn by `@pierre/diffs`, which only this and its rows are to know of. */

import { processFile, registerCustomTheme } from "@pierre/diffs";
import { CodeView, type CodeViewHandle } from "@pierre/diffs/react";
import {
  type ReactNode,
  type Ref,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import type { DiffedFile, RepoPath } from "../api.generated";
import { host } from "../host";
import type { FileAt } from "../routes";
import { CR_CSS, clearCrs, paintCrs } from "./crs";
import { besideFile, firstChange, type LineAt, lineFrom, moved, present, rows } from "./lines";

export type Cursor = {
  /** Move by some lines, or beyond either end to it. */
  move(by: number): void;
  /** Scroll by most of what is in view, to the first line then in view, or at either end to it. */
  page(direction: 1 | -1): void;
  /** Move to the next or previous of the files. */
  file(direction: 1 | -1): void;
  /** The line of a file as it now is that the cursor is on, if there are lines. */
  at(): Required<FileAt> | undefined;
  /** Ask for text to find. */
  find(): void;
};

const LINE_HEIGHT = 20;
/** That of `.drawn .file`. */
const HEADER_HEIGHT = 40;

/** The editor's own theme once told of it, by a new name each time as one cannot be replaced. */
let editorTheme: string | undefined;
const onTheme = new Set<() => void>();
let themes = 0;
host.onTheme?.((theme) => {
  editorTheme = undefined;
  if (theme !== null) {
    const name = `editor-${themes++}`;
    registerCustomTheme(name, async () => ({ ...theme, name }));
    editorTheme = name;
  }
  onTheme.forEach((changed) => changed());
});

function useTheme() {
  const editor = useSyncExternalStore(
    (changed) => {
      onTheme.add(changed);
      return () => onTheme.delete(changed);
    },
    () => editorTheme,
  );
  return editor ?? { light: "pierre-light", dark: "pierre-dark" };
}

/** The diff of a file whose lines are to be drawn, if there are any. */
function parsed({ file: { path }, contents }: DiffedFile) {
  if (contents.kind !== "text" || contents.hunks === "") {
    return undefined;
  }
  const file = (contents: string) => ({ name: path, contents });
  // The core's hunks rather than its own, so that every frontend diffs alike. Named only
  // once parsed, as a path in a patch is read with git's quoting.
  const diff = processFile(`--- file\n+++ file\n${contents.hunks}`, {
    oldFile: file(contents.before),
    newFile: file(contents.after),
    isGitDiff: false,
    throwOnError: true,
  });
  return { ...diff!, name: path };
}

export default function Drawn(props: {
  files: DiffedFile[];
  split: boolean;
  /** A line of the first to start on, of the after side. */
  line?: number;
  cursor: Ref<Cursor>;
  /** What to head each file with, if anything. */
  heading?(file: DiffedFile): ReactNode;
}) {
  const { files, split, line, heading } = props;
  const view = useRef<CodeViewHandle<undefined, undefined>>(null);
  const theme = useTheme();
  const diffs = useMemo(() => files.map((file) => ({ path: file.file.path, diff: parsed(file) })), [files]);
  // Without a new version, a file already drawn stays as it was.
  const drawings = useRef(0);
  const items = useMemo(() => {
    const version = drawings.current++;
    return diffs.map(({ path, diff }) =>
      diff === undefined
        ? { id: path, version, type: "file" as const, file: { name: path, contents: "" }, collapsed: true }
        : { id: path, version, type: "diff" as const, fileDiff: diff },
    );
  }, [diffs]);
  const lines = useMemo(
    () => diffs.flatMap(({ path, diff }) => (diff === undefined ? [] : rows(path, diff, split))),
    [diffs, split],
  );
  const [at, setAt] = useState<LineAt | undefined>(() =>
    line === undefined ? firstChange(lines) : { path: files[0]!.file.path, side: "additions", line },
  );
  const headed = heading !== undefined;
  const crs = useMemo(
    () => new Map(files.map(({ file, contents }) => [file.path, contents.kind === "text" ? contents.crs : []])),
    [files],
  );
  const options = useMemo(
    () => ({
      theme,
      diffStyle: split ? ("split" as const) : ("unified" as const),
      disableFileHeader: !headed,
      stickyHeaders: headed,
      overflow: "wrap" as const,
      hunkSeparators: "line-info" as const,
      itemMetrics: { lineHeight: LINE_HEIGHT, diffHeaderHeight: HEADER_HEIGHT },
      unsafeCSS: CR_CSS,
      onPostRender: (
        node: HTMLElement,
        _: unknown,
        phase: "mount" | "update" | "unmount",
        { item }: { item: { id: string } },
      ) => (phase === "unmount" ? clearCrs(node) : paintCrs(node, crs.get(item.id as RepoPath) ?? [])),
      onLineClick: (
        { lineNumber, annotationSide }: { lineNumber: number; annotationSide?: LineAt["side"] },
        { item }: { item: { id: string } },
      ) => setAt({ path: item.id as RepoPath, side: annotationSide ?? "additions", line: lineNumber }),
    }),
    [split, theme, headed, crs],
  );
  const show = ({ path, side, line }: LineAt, align: "nearest" | "center") =>
    view.current!.scrollTo({
      type: "line",
      id: path,
      lineNumber: line,
      side,
      align,
      offset: 2 * LINE_HEIGHT + (headed ? HEADER_HEIGHT : 0),
    });
  const move = (by: number) => {
    if (at !== undefined) {
      const to = moved(lines, at, by);
      setAt(to);
      show(to, "nearest");
    }
  };
  const page = (direction: 1 | -1) => {
    const shown = view.current!.getInstance()!;
    const from = shown.getScrollTop();
    const by = Math.max(LINE_HEIGHT, shown.getHeight() - 2 * LINE_HEIGHT - (headed ? HEADER_HEIGHT : 0));
    shown.scrollToAnchor({ type: "position", position: from + direction * by });
    // Now rather than with the next frame, to tell what is then in view.
    shown.render(true);
    const top = shown.captureScrollAnchor();
    if (shown.getScrollTop() === from || top.type === "position") {
      move(direction * Infinity);
      return;
    }
    const path = top.id as RepoPath;
    const line = top.type === "line" ? top.lineNumber : 1;
    setAt(lineFrom(lines, { path, side: (top.type === "line" && top.side) || "additions", line }) ?? at);
  };
  useImperativeHandle(props.cursor, () => ({
    move,
    page,
    file(direction) {
      const to = at && besideFile(lines, at, direction);
      if (to !== undefined) {
        setAt(to);
        view.current!.scrollTo({ type: "item", id: to.path, align: "start" });
      }
    },
    at: () => at && { path: at.path, line: present(lines, at) },
    find: () => view.current!.openSearch({ mode: "find" }),
  }));
  useEffect(() => {
    if (line !== undefined) {
      show(at!, "center");
    }
    // Where to start, whatever moves after.
  }, []);
  return (
    <CodeView
      ref={view}
      className="drawn"
      items={items}
      options={options}
      renderCustomHeader={heading && (({ id }) => heading(files.find(({ file }) => file.path === id)!))}
      selectedLines={
        at === undefined
          ? null
          : { id: at.path, range: { start: at.line, end: at.line, side: at.side, endSide: at.side } }
      }
    />
  );
}
