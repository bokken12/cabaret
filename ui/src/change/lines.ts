/** The lines of a diff, for a cursor to move along. */

import type { FileDiffMetadata } from "@pierre/diffs";

/** A line of one side, counted from one. */
export type LineAt = { side: "deletions" | "additions"; line: number };

/** What is shown side by side, or the one line where only one is. */
export type Row = { changed: boolean; deletions?: number; additions?: number };

/** The rows of `diff`'s hunks from top to bottom, without what is folded between them. */
export function rows({ hunks }: Pick<FileDiffMetadata, "hunks">, split: boolean): Row[] {
  const from = (index: number, length: number) => Array.from({ length }, (_, at) => index + at + 1);
  return hunks
    .flatMap(({ hunkContent }) => hunkContent)
    .flatMap((content): Row[] => {
      const { deletionLineIndex, additionLineIndex } = content;
      if (content.type === "context") {
        const additions = from(additionLineIndex, content.lines);
        return additions.map((line, at) => ({
          changed: false,
          deletions: deletionLineIndex + at + 1,
          additions: line,
        }));
      }
      const deletions = from(deletionLineIndex, content.deletions);
      const additions = from(additionLineIndex, content.additions);
      return split
        ? from(0, Math.max(deletions.length, additions.length)).map((nth) => ({
            changed: true,
            deletions: deletions[nth - 1],
            additions: additions[nth - 1],
          }))
        : [
            ...deletions.map((line) => ({ changed: true, deletions: line })),
            ...additions.map((line) => ({ changed: true, additions: line })),
          ];
    });
}

/** The line a cursor on `row` is on: as it now is, where it still is. */
export const lineOf = ({ deletions, additions }: Row): LineAt =>
  additions === undefined ? { side: "deletions", line: deletions! } : { side: "additions", line: additions };

/** Where the first change is, to start from. */
export const firstChange = (rows: Row[]): number =>
  Math.max(
    0,
    rows.findIndex(({ changed }) => changed),
  );

/** The row to move to from `at`, which may be on a line unfolded between those of `rows`. */
export function moved(rows: Row[], { side, line }: LineAt, by: number): Row {
  const next = rows.findIndex((row) => (row[side] ?? 0) >= line);
  const index = next < 0 ? rows.length : next;
  // From between two rows, the one after is already a step down.
  const to = rows[index]?.[side] === line || by < 0 ? index + by : index + by - 1;
  return rows[Math.max(0, Math.min(rows.length - 1, to))]!;
}

/** The line of the file as it now is that `at` is, or for one gone the line now in its place. */
export function present(rows: Row[], { side, line }: LineAt): number {
  if (side === "additions") {
    return line;
  }
  const index = rows.findIndex((row) => row.deletions === line);
  const now = ({ additions }: Row) => additions !== undefined;
  return (rows.slice(Math.max(0, index)).find(now) ?? rows.findLast(now))?.additions ?? 1;
}
