/** Moving along the rows of a page, and selecting some. */

import type { Command } from "./commands";

/** Where the cursor of a list is, and where a selection reaching to it starts. */
export type Spot = { key?: string; index: number; anchor?: string };

export type Listing = {
  cursor: string | undefined;
  /** What is selected; nothing unless a selection was started. */
  selected: string[];
  moveTo(key: string): void;
  clear(): void;
  commands: Command[];
};

/** The list of `keys` at `spot`, or at `start` until the cursor is first moved. */
export function listing(
  keys: string[],
  spot: Spot | undefined,
  onSpot: (spot: Spot) => void,
  start: string | undefined = keys[0],
): Listing {
  const found = keys.indexOf(spot?.key ?? start ?? "");
  // Where one that is gone was, so that working through a list moves along it.
  const index = found >= 0 ? found : Math.min(spot?.index ?? 0, keys.length - 1);
  const cursor = keys[index];
  const anchor = spot?.anchor;
  const anchored = anchor === undefined ? -1 : keys.indexOf(anchor);
  const move = (to: number) => {
    const next = Math.max(0, Math.min(keys.length - 1, to));
    onSpot({ key: keys[next], index: next, anchor });
  };
  return {
    cursor,
    selected: anchored < 0 ? [] : keys.slice(Math.min(anchored, index), Math.max(anchored, index) + 1),
    moveTo: (key) => onSpot({ key, index: Math.max(0, keys.indexOf(key)) }),
    clear: () => onSpot({ key: cursor, index }),
    commands: [
      { keys: ["j"], label: "Down", run: () => move(index + 1) },
      { keys: ["k"], label: "Up", run: () => move(index - 1) },
      { keys: ["g", "g"], label: "To the top", run: () => move(0) },
      { keys: ["G"], label: "To the bottom", run: () => move(keys.length - 1) },
      {
        keys: ["V"],
        label: "Select from here",
        run: () => onSpot({ key: cursor, index, anchor: anchored < 0 ? cursor : undefined }),
      },
    ],
  };
}
