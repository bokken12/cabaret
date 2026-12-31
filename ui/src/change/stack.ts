/** The ancestors and descendants of a change. */

import type { ChangeId, Detail, OpenChange } from "../api.generated";
import type { GraphNode } from "../graph/layout";

export type StackNode = GraphNode & { key: ChangeId; title: string };

/** Those of `detail` among `open`, with it and its parents, which need not be open themselves. */
export function stack(detail: Detail, open: OpenChange[]): StackNode[] {
  const known = new Map<ChangeId, OpenChange>(
    detail.parents.map(({ id, title }) => [id, { change: id, title, parents: [] }]),
  );
  for (const change of open) {
    known.set(change.change, change);
  }
  const parents = detail.parents.map(({ id }) => id);
  known.set(detail.change, { change: detail.change, title: detail.title, parents });
  const children = Map.groupBy(
    [...known.values()].flatMap(({ change, parents }) => parents.map((parent) => ({ change, parent }))),
    ({ parent }) => parent,
  );
  const reach = (next: (change: ChangeId) => ChangeId[]) => {
    const found = new Set([detail.change]);
    // A set visits what is added while it is gone through.
    for (const change of found) {
      next(change)
        .filter((change) => known.has(change))
        .forEach((change) => found.add(change));
    }
    return found;
  };
  const related = reach((change) => known.get(change)!.parents).union(
    reach((change) => (children.get(change) ?? []).map(({ change }) => change)),
  );
  return [...related]
    .map((change) => {
      const { title, parents } = known.get(change)!;
      return { key: change, title: title ?? change, parents: parents.filter((parent) => related.has(parent)) };
    })
    .sort((a, b) => a.title.localeCompare(b.title) || a.key.localeCompare(b.key));
}
