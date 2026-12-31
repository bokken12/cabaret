/** Where a change is in its life: written, read by its owners, read by everyone else asked, landed. */

import type { Detail, Reviewer, Reviewing } from "../api.generated";
import { count, shortName } from "../words";

export type Stage = {
  name: string;
  note: string;
  /** Left behind with its work done or not, where the change is, or still to come. */
  state: "done" | "unfinished" | "current" | "ahead";
  /** What to set reviewing to for the change to be here; nothing for landing, which is no setting. */
  reviewing?: Reviewing;
};

const REVIEWING: Reviewing[] = ["none", "owners", "all"];

/** A reviewer, and whether they are done, waited on, or have yet to be asked. */
export type Standing = Reviewer & { state: "done" | "waiting" | "unasked" };

/** Owners before others, and in each those waited on first. */
export function standings({ reviewers, reviewing, land, landed }: Detail): Standing[] {
  // Once landed it is held back from nobody.
  const stage = land !== null || landed !== null ? "all" : reviewing;
  const state = ({ owner, endorsed, left }: Reviewer): Standing["state"] => {
    if (left === 0 && (endorsed || !owner)) {
      return "done";
    }
    return stage === "all" || (owner && stage === "owners") ? "waiting" : "unasked";
  };
  const done = ({ state }: Standing) => Number(state === "done");
  return reviewers
    .map((reviewer) => ({ ...reviewer, state: state(reviewer) }))
    .sort((a, b) => Number(b.owner) - Number(a.owner) || done(a) - done(b));
}

/** The next steps of a change that has only to land. */
const LANDING = new Set(["land", "queued", "landAgain", "landParents"]);

export function lifecycle(detail: Detail): Stage[] {
  const { reviewing, reviewers, landed, now, parents } = detail;
  const has = landed !== null || detail.land !== null;
  const at = has || LANDING.has(now?.nextStep?.kind ?? "") ? 3 : REVIEWING.indexOf(reviewing);
  const owners = reviewers.filter(({ owner }) => owner);
  const others = reviewers.filter(({ owner }) => !owner);
  const endorsed = owners.filter(({ endorsed }) => endorsed).length;
  const waiting = others.filter(({ blocks }) => blocks);
  const owned = endorsed === owners.length && owners.every(({ blocks }) => !blocks);
  const state = (stage: number, done: boolean): Stage["state"] => {
    if (stage === at) {
      return has ? "done" : "current";
    }
    return stage > at ? "ahead" : done ? "done" : "unfinished";
  };
  const [parent] = parents;
  return [
    { name: "Draft", note: "", state: state(0, true), reviewing: "none" },
    {
      name: "Owners",
      note: at === 0 ? owners.map(({ who }) => shortName(who)).join(", ") : `${endorsed} of ${owners.length} endorsed`,
      state: state(1, owned),
      reviewing: "owners",
    },
    {
      name: "Everyone",
      note:
        waiting.length > 0
          ? `${count(waiting.length, "more reviewer")}`
          : others.length > 0
            ? "All read"
            : "Nobody else to ask",
      state: state(2, waiting.length === 0),
      reviewing: "all",
    },
    {
      name: has ? "Landed" : "Land",
      note: has ? "" : parents.length === 1 ? `into ${parent!.title ?? parent!.id}` : "once it has one parent",
      state: state(3, has),
    },
  ];
}
