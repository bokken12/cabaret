/** What home shows: the changes that concern the viewer, sorted into sections. */

import type { ChangeId, Concern, Concerns, Urgency } from "../api.generated";

export type SectionName = "inbox" | "outbox" | "workspaces";

export type HomeNode = {
  key: string;
  parents: string[];
  concern: Concern;
  /** Whether the section is about it, rather than about a descendant of it. */
  about: boolean;
};

export type Section = { name: SectionName; nodes: HomeNode[]; count: number };

/** Most urgent first. */
const URGENCIES: Urgency[] = ["asked", "broken", "sole", "shared", "chore", "catchUp"];

const ABOUT: Record<SectionName, (concern: Concern) => boolean> = {
  inbox: ({ task }) => task !== null,
  outbox: ({ shepherding, awaited }) => shepherding !== null || awaited > 0,
  workspaces: ({ workspace }) => workspace !== null,
};

/** Apart from that of the change as it now is, whose key is its id. */
const keyOf = ({ change, land }: Concern): string => (land === null ? change : `${change}@${land}`);

/** Closed under parents, stacks and siblings by the most urgent thing in them where `ranked`, then by title. */
function gather(changes: Concern[], about: (concern: Concern) => boolean, ranked: boolean): HomeNode[] {
  const current = new Map(changes.filter(({ land }) => land === null).map((concern) => [concern.change, concern]));
  const nodes = new Map<string, HomeNode>();
  const rank = new Map<string, number>();
  const visit = (concern: Concern, urgency: number) => {
    const key = keyOf(concern);
    const before = rank.get(key);
    if (before !== undefined && before <= urgency) {
      return;
    }
    rank.set(key, urgency);
    nodes.set(key, { key, parents: concern.parents, concern, about: about(concern) });
    for (const parent of concern.parents) {
      visit(current.get(parent)!, urgency);
    }
  };
  for (const concern of changes.filter(about)) {
    const urgency = ranked && concern.task !== null ? URGENCIES.indexOf(concern.task.urgency) : URGENCIES.length;
    visit(concern, urgency);
  }
  const name = ({ concern: { title, change } }: HomeNode) => title ?? change;
  return [...nodes.values()].sort(
    (a, b) => rank.get(a.key)! - rank.get(b.key)! || name(a).localeCompare(name(b)) || a.key.localeCompare(b.key),
  );
}

export function sections({ changes }: Concerns): Section[] {
  const names: SectionName[] = ["inbox", "outbox"];
  // Only someone at the device is told of its workspaces.
  if (changes.some(ABOUT.workspaces)) {
    names.push("workspaces");
  }
  return names.map((name) => {
    const nodes = gather(changes, ABOUT[name], name === "inbox");
    return { name, nodes, count: nodes.filter(({ about }) => about).length };
  });
}

/** What to call a change: its title, or its id without one. */
export function namer({ changes }: Concerns): (change: ChangeId) => string {
  const titles = new Map(changes.map(({ change, title }) => [change, title]));
  return (change) => titles.get(change) ?? change;
}
