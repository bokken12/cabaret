/** The ancestors and descendants of a change. */

import type { ChangeId, Detail, OpenChange } from "../api.generated";
import type { GraphNode } from "../graph/layout";

export type StackNode = GraphNode & { key: ChangeId; title: string };

type Known = Pick<OpenChange, "change" | "title" | "parents" | "owners">;

export type Relatives = {
  known: Map<ChangeId, Known>;
  /** Nearest first, and of those as near the viewer's own first, then by title. */
  ancestors: ChangeId[];
  descendants: ChangeId[];
};

/** The relatives of `detail` among `open`, and its parents, which need not be open themselves. */
export function relatives(detail: Detail, open: OpenChange[]): Relatives {
  const known = new Map<ChangeId, Known>(
    detail.parents.map(({ id, title }) => [id, { change: id, title, parents: [], owners: [] }]),
  );
  for (const change of open) {
    known.set(change.change, change);
  }
  const { change, title } = detail;
  known.set(change, { change, title, parents: detail.parents.map(({ id }) => id), owners: [] });
  const children = Map.groupBy(
    [...known.values()].flatMap(({ change, parents }) => parents.map((parent) => ({ change, parent }))),
    ({ parent }) => parent,
  );
  const order = new Map(
    [...known.values()]
      .map(({ change, title, owners }) => ({ change, name: title ?? change, yours: owners.includes(detail.viewer) }))
      .sort((a, b) => Number(b.yours) - Number(a.yours) || a.name.localeCompare(b.name))
      .map(({ change }, at) => [change, at]),
  );
  const reach = (next: (change: ChangeId) => ChangeId[]) => {
    const found = new Set([change]);
    for (let generation = [change]; generation.length > 0;) {
      generation = [...new Set(generation.flatMap(next))]
        .filter((change) => known.has(change) && !found.has(change))
        .sort((a, b) => order.get(a)! - order.get(b)!);
      generation.forEach((change) => found.add(change));
    }
    return [...found].slice(1);
  };
  const ancestors = reach((change) => known.get(change)!.parents);
  const descendants = reach((change) => (children.get(change) ?? []).map(({ change }) => change));
  return { known, ancestors, descendants: descendants.filter((change) => !ancestors.includes(change)) };
}

/** How many of each to show. */
export type Limits = { ancestors: number; descendants: number };

/** Trunks can have thousands of descendants, which a page about one change has no use for all of. */
export const LIMITS: Limits = { ancestors: 8, descendants: 12 };

/** The nearest relatives of `change`, and it, in the order to lay them out. */
export function stack(change: ChangeId, { known, ancestors, descendants }: Relatives, limits: Limits): StackNode[] {
  // Each is reached through one nearer, so what is cut short still hangs together.
  const nearest = [...ancestors.slice(0, limits.ancestors), change, ...descendants.slice(0, limits.descendants)];
  const shown = new Set(nearest);
  // Not every parent known: each was read at its own moment, between which two may have traded places.
  const above = new Set(ancestors);
  const isParent = (parent: ChangeId, child: ChangeId) => shown.has(parent) && (!above.has(child) || above.has(parent));
  return nearest
    .map((change) => {
      const { title, parents } = known.get(change)!;
      return { key: change, title: title ?? change, parents: parents.filter((parent) => isParent(parent, change)) };
    })
    .sort((a, b) => a.title.localeCompare(b.title) || a.key.localeCompare(b.key));
}
