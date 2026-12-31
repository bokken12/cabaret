/** The lines of diffs, for a cursor to move along. */

import type { FileDiffMetadata } from "@pierre/diffs";

import type { RepoPath } from "../api.generated";

/** A line of one side of a file, counted from one. */
export type LineAt = { path: RepoPath; side: "deletions" | "additions"; line: number };

/** What is shown side by side, or the one line where only one is. */
export type Row = { path: RepoPath; changed: boolean; deletions?: number; additions?: number };

/** The rows of the hunks of the file at `path` from top to bottom, without what is folded between them. */
export function rows(path: RepoPath, { hunks }: Pick<FileDiffMetadata, "hunks">, split: boolean): Row[] {
  const from = (index: number, length: number) => Array.from({ length }, (_, at) => index + at + 1);
  return hunks
    .flatMap(({ hunkContent }) => hunkContent)
    .flatMap((content): Row[] => {
      const { deletionLineIndex, additionLineIndex } = content;
      if (content.type === "context") {
        const additions = from(additionLineIndex, content.lines);
        return additions.map((line, at) => ({
          path,
          changed: false,
          deletions: deletionLineIndex + at + 1,
          additions: line,
        }));
      }
      const deletions = from(deletionLineIndex, content.deletions);
      const additions = from(additionLineIndex, content.additions);
      return split
        ? from(0, Math.max(deletions.length, additions.length)).map((nth) => ({
            path,
            changed: true,
            deletions: deletions[nth - 1],
            additions: additions[nth - 1],
          }))
        : [
            ...deletions.map((line) => ({ path, changed: true, deletions: line })),
            ...additions.map((line) => ({ path, changed: true, additions: line })),
          ];
    });
}

/** The line a cursor on `row` is on: as it now is, where it still is. */
const lineOf = ({ path, deletions, additions }: Row): LineAt =>
  additions === undefined
    ? { path, side: "deletions", line: deletions! }
    : { path, side: "additions", line: additions };

/** The first change, of the file at `path` or else of any, if there are lines. */
export function firstChange(rows: Row[], path?: RepoPath): LineAt | undefined {
  const within = path === undefined ? rows : rows.filter((row) => row.path === path);
  const row = within.find(({ changed }) => changed) ?? within[0];
  return row && lineOf(row);
}

/** The first line at or after `line` of its file, where that is among `rows`. */
export function lineFrom(rows: Row[], { path, side, line }: LineAt): LineAt | undefined {
  const row = rows.find((row) => row.path === path && (row[side] ?? 0) >= line);
  return row && lineOf(row);
}

/** Where moving by some rows leads from `at`, which may be on a line unfolded between those of `rows`. */
export function moved(rows: Row[], { path, side, line }: LineAt, by: number): LineAt {
  const next = rows.findIndex((row) => row.path === path && (row[side] ?? 0) >= line);
  const index = next < 0 ? rows.findLastIndex((row) => row.path === path) + 1 : next;
  // From between two rows, the one after is already a step down.
  const on = next >= 0 && rows[next]![side] === line;
  const to = on || by < 0 ? index + by : index + by - 1;
  return lineOf(rows[Math.max(0, Math.min(rows.length - 1, to))]!);
}

/** The first change of the next file with lines, or of the one before for a `by` of -1. */
export function besideFile(rows: Row[], { path }: LineAt, by: 1 | -1): LineAt | undefined {
  const paths = [...new Set(rows.map((row) => row.path))];
  const beside = paths[paths.indexOf(path) + by];
  return beside && firstChange(rows, beside);
}

/** The line of the file as it now is that `at` is, or for one gone the line now in its place. */
export function present(rows: Row[], { path, side, line }: LineAt): number {
  if (side === "additions") {
    return line;
  }
  const within = rows.filter((row) => row.path === path);
  const index = within.findIndex((row) => row.deletions === line);
  const now = ({ additions }: Row) => additions !== undefined;
  return (within.slice(Math.max(0, index)).find(now) ?? within.findLast(now))?.additions ?? 1;
}
