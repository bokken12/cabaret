/** Painting the `CR`s in lines already drawn, over how their language is highlighted. */

import type { CrStanding, DiffedCr } from "../api.generated";

const STYLES: Record<CrStanding, string> = {
  yours: "color: var(--warn); background-color: color-mix(in srgb, var(--warn) 22%, transparent)",
  others: "color: var(--warn)",
  later: "color: var(--muted)",
};

/** For within the shadow root that lines are drawn in, as only its own styles reach them. */
export const CR_CSS = Object.entries(STYLES)
  .map(([standing, css]) => `::highlight(cr-${standing}) { ${css} }`)
  .join("\n");

const painted = new WeakMap<HTMLElement, { standing: CrStanding; range: Range }[]>();

function highlight(standing: CrStanding): Highlight {
  const name = `cr-${standing}`;
  const highlight = CSS.highlights.get(name) ?? new Highlight();
  CSS.highlights.set(name, highlight);
  return highlight;
}

/** What `start` to `end` of the text of `line` spans, however it is split up. */
function rangeOf(line: Element, start: number, end: number): Range | undefined {
  const range = document.createRange();
  const texts = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
  let from = 0;
  for (let node = texts.nextNode(); node !== null; node = texts.nextNode()) {
    const to = from + (node as Text).length;
    if (from <= start && start < to) {
      range.setStart(node, start - from);
    }
    if (end <= to) {
      range.setEnd(node, end - from);
      return range;
    }
    from = to;
  }
  return undefined;
}

/** Paint `crs`, of a file as it now is, on those of its lines that are drawn in `file`. */
export function paintCrs(file: HTMLElement, crs: DiffedCr[]): void {
  clearCrs(file);
  const ranges = crs.flatMap(({ line, marker, standing }) => {
    const drawn = file.shadowRoot!.querySelector(
      `[data-code]:not([data-deletions]) [data-line="${line}"]:not([data-line-type="change-deletion"])`,
    );
    const range = drawn === null ? undefined : rangeOf(drawn, marker.start, marker.end);
    return range === undefined ? [] : [{ standing, range }];
  });
  ranges.forEach(({ standing, range }) => highlight(standing).add(range));
  painted.set(file, ranges);
}

export function clearCrs(file: HTMLElement): void {
  painted.get(file)?.forEach(({ standing, range }) => highlight(standing).delete(range));
  painted.delete(file);
}
