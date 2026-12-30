/** How facts are put into words. */

import type { ChangeId, Freshness, Identity, NextStep, Urgency } from "./api.generated";

export const count = (many: number, thing: string): string => `${many} ${thing}${many === 1 ? "" : "s"}`;

/** Someone by the part of their identity that tells them from others: `alice`, of `alice@example.com` or `github:alice`. */
export const shortName = (identity: Identity): string => identity.replace(/^github:/, "").replace(/@.*$/, "");

const listed = new Intl.ListFormat("en", { type: "conjunction" });

/** What `step` asks for, with `you` for the viewer. */
export function phrase(step: NextStep, viewer: Identity, called: (change: ChangeId) => string): string {
  const people = (identities: Identity[]) =>
    listed.format(identities.map((identity) => (identity === viewer ? "you" : shortName(identity))));
  const changes = (ids: ChangeId[]) => listed.format(ids.map(called));
  switch (step.kind) {
    case "unarchive":
      return "Unarchive for newer commits";
    case "addCode":
      return "Add code";
    case "fixParents":
      return "Fix parents";
    case "resolveConflicts":
      return `Resolve conflicts in ${count(step.files.length, "file")}`;
    case "resolveParentConflicts":
      return `Conflicts in ${changes(step.parents)}`;
    case "rebase":
      return `Rebase onto ${changes(step.parents)}`;
    case "fixObligations":
      return "Fix obligations";
    case "sync":
      return "Sync with origin";
    case "fixCrs":
      return step.asked.length === 0 ? "Fix CRs" : `CR fixes by ${people(step.asked)}`;
    case "requestReview":
      return "Request review";
    case "review":
      return `Review by ${people(step.reviewers)}`;
    case "addOwners":
      return "Add owners";
    case "endorse":
      return `Endorsement by ${people(step.owners)}`;
    case "landParents":
      return `Lands after ${changes(step.parents)}`;
    case "land":
      return "Ready to land";
    case "queued":
      return "Queued to land";
    case "landAgain":
      return "Dropped from the merge queue";
  }
}

/** Why something wants the viewer as soon as it does; nothing where it goes without saying. */
export const WHY: Record<Urgency, string | undefined> = {
  asked: "Someone asks you in a CR",
  broken: "Broken until you mend it",
  sole: "Waiting on you alone",
  shared: "Waiting on you and others",
  chore: undefined,
  catchUp: "Nothing waits for this",
};

const UNITS: [number, Intl.RelativeTimeFormatUnit][] = [
  [86400, "day"],
  [3600, "hour"],
  [60, "minute"],
];

/** In seconds; hosts sync every minute or so, thus one this far behind has stopped. */
const STALE = 600;

/** Whether what is shown may well be out of date, which is worth saying unasked. */
export const isStale = (freshness: Freshness, now: Date): boolean =>
  freshness.kind === "never" || (freshness.kind === "at" && now.getTime() / 1000 - freshness.at > STALE);

export function synced(freshness: Freshness, now: Date): string | undefined {
  switch (freshness.kind) {
    case "alone":
      return undefined;
    case "never":
      return "Never synced";
    case "at": {
      const age = now.getTime() / 1000 - freshness.at;
      const unit = UNITS.find(([seconds]) => age >= seconds);
      if (unit === undefined) {
        return "Synced just now";
      }
      const [seconds, name] = unit;
      return `Synced ${new Intl.RelativeTimeFormat("en").format(-Math.floor(age / seconds), name)}`;
    }
  }
}
