/** How facts are put into words. */

import type {
  Action,
  WorkspaceAction,
  Concern,
  ChangeId,
  Freshness,
  Identity,
  NamedChange,
  NextStep,
  RepoPath,
  Safeguard,
  Urgency,
} from "./api.generated";

export const count = (many: number, thing: string): string => `${many} ${thing}${many === 1 ? "" : "s"}`;

/** Someone by the part of their identity that tells them from others: `alice`, of `alice@example.com` or `github:alice`. */
export const shortName = (identity: Identity): string => identity.replace(/^github:/, "").replace(/@.*$/, "");

const listed = new Intl.ListFormat("en", { type: "conjunction" });

/** Some people by name, with `you` first for the viewer. */
export function people(identities: Identity[], viewer: Identity): string {
  const others = identities.filter((identity) => identity !== viewer).map(shortName);
  return listed.format(others.length === identities.length ? others : ["you", ...others]);
}

/** What `step` asks for, with `you` for the viewer. */
export function phrase(step: NextStep, viewer: Identity, called: (change: ChangeId) => string): string {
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
      return step.asked.length === 0 ? "Fix CRs" : `CR fixes by ${people(step.asked, viewer)}`;
    case "requestReview":
      return "Request review";
    case "review":
      return listed.format([
        `Review by ${people(step.reviewers, viewer)}`,
        ...(step.endorsers.length === 0 ? [] : [`endorsement by ${people(step.endorsers, viewer)}`]),
      ]);
    case "addOwners":
      return "Add owners";
    case "endorse":
      return `Endorsement by ${people(step.owners, viewer)}`;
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

/**
 * What a change's color says of it. Most have none, so that those that do stand out: broken until
 * mended, held up by `CR`s, or done but for landing.
 */
export type Tone = "broken" | "crs" | "ready";

export function tone({ task, shepherding, asking, awaited }: Concern): Tone | undefined {
  const step = shepherding?.nextStep ?? null;
  return (
    (step === null ? undefined : stepTone(step)) ??
    (task?.what.kind === "fixCrs" || asking + awaited > 0 ? "crs" : undefined)
  );
}

export function stepTone({ kind }: NextStep): Tone | undefined {
  switch (kind) {
    case "resolveConflicts":
    case "fixObligations":
    case "landAgain":
      return "broken";
    case "land":
    case "queued":
      return "ready";
    case "fixCrs":
      return "crs";
  }
}

/** What `step` is for, to whoever has yet to learn a change's life. */
export function why(step: NextStep): string {
  switch (step.kind) {
    case "unarchive":
      return "It is archived, and has since gained commits.";
    case "addCode":
      return "It has nothing its parents lack.";
    case "fixParents":
      return "A parent is archived, or an ancestor of another.";
    case "resolveConflicts":
      return "Conflicts come before anything else.";
    case "resolveParentConflicts":
      return "A rebase would bring them along.";
    case "rebase":
      return "New commits have landed there since.";
    case "fixObligations":
      return `Who must review is unknown until ${listed.format(Object.keys(step.broken))} can be read.`;
    case "sync":
      return "Origin has commits that are not here.";
    case "fixCrs":
      return "CRs are fixed before a change lands.";
    case "requestReview":
      return "Nobody is asked to read a draft. Its owners go first.";
    case "review":
      return "Everyone asked reads their files before it lands.";
    case "addOwners":
      return "It has fewer than it is to have.";
    case "endorse":
      return "Every owner approves a change before it lands.";
    case "landParents":
      return "A change lands into one parent, and this has several.";
    case "land":
      return "Read by everyone asked, and endorsed by its owners.";
    case "queued":
      return "The merge queue lands it from here.";
    case "landAgain":
      return step.reason ?? "The queue gave no reason.";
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

/** What an action does, as a button says it. */
export const VERBS: Record<(Action | WorkspaceAction)["kind"] | "create", string> = {
  create: "Create",
  mark: "Mark",
  endorse: "Endorse",
  unendorse: "Withdraw",
  rebase: "Rebase",
  land: "Land",
  setReviewing: "Change reviewing",
  archive: "Archive",
  unarchive: "Unarchive",
  setPermanent: "Change permanence",
  addParent: "Add parent",
  removeParent: "Remove parent",
  fixParents: "Fix parents",
  addOwner: "Add owner",
  removeOwner: "Remove owner",
  setTitle: "Set title",
  setDescription: "Set description",
  commit: "Commit",
  discard: "Discard",
  addWorkspace: "Create workspace",
  removeWorkspace: "Delete workspace",
  checkOut: "Check out",
};

const capitalized = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** What is the matter, more of what there is to know about it, and the files it is in. */
export type Concerning = { what: string; more?: string; files?: RepoPath[] };

/** What `safeguard` stopped an action for. */
export function concerning(safeguard: Safeguard, viewer: Identity): Concerning {
  const who = (identities: Identity[]) => people(identities, viewer);
  const changes = (named: NamedChange[]) => listed.format(named.map(({ id, title }) => title ?? id));
  const have = (identities: Identity[]) => (identities.length === 1 && identities[0] !== viewer ? "has" : "have");
  switch (safeguard.kind) {
    case "base-moves":
      return { what: "The diff would grow", more: `It would take in the work of ${changes(safeguard.removed)}.` };
    case "broken-obligations":
      return { what: "Who must review is unknown", more: "These cannot be read:", files: safeguard.files };
    case "conflicted":
      return { what: "Conflicts are left to resolve", files: safeguard.files };
    case "few-owners":
      return { what: "Too few owners", more: `It has ${safeguard.owners}, and is to have ${safeguard.minimum}.` };
    case "impermanent-parents":
      return { what: "It could be left nowhere to land", more: `Not permanent: ${changes(safeguard.parents)}.` };
    case "long-title":
      return {
        what: "The title is long",
        more: `At ${safeguard.length} characters, some may belong in the description.`,
      };
    case "no-common-ancestor":
      return { what: "It could never land", more: `${changes(safeguard.parents)} share no history.` };
    case "non-owner":
      return {
        what: "It isn’t yours",
        more: safeguard.owners.length === 0 ? "Nobody owns it." : `It belongs to ${who(safeguard.owners)}.`,
      };
    case "open-children":
      return { what: "It has open children", more: `Still to land into it: ${changes(safeguard.children)}.` };
    case "ownerless":
      return { what: "Nobody would own it" };
    case "parent-conflicted":
      return {
        what: "Conflicts would come along",
        more: `${changes([safeguard.parent])} has them in:`,
        files: safeguard.files,
      };
    case "parentless":
      return { what: "It would have nowhere to land" };
    case "parent-unreviewed":
      return {
        what: "What it lands into isn’t fully reviewed",
        more: `${capitalized(who(safeguard.reviewers))} ${have(safeguard.reviewers)} files of ${changes([safeguard.parent])} left to read.`,
      };
    case "permanent":
      return { what: "It is meant to be permanent" };
    case "removes-others":
      return {
        what: "Others may lose track of it",
        more: `${capitalized(who(safeguard.owners))} would no longer own it.`,
      };
    case "short-id":
      return { what: "The id is short", more: `Someone else may well choose ${safeguard.id} too.` };
    case "stale-obligations":
      return {
        what: "Who must review may have changed",
        more: `Rebase first: ${changes([safeguard.parent])} has since changed`,
        files: safeguard.files,
      };
    case "uncommitted":
      return { what: "Uncommitted work would be lost", more: `It is in the workspace ${safeguard.workspace}.` };
    case "unendorsed":
      return { what: "Not endorsed yet", more: `Waiting on ${who(safeguard.owners)}.` };
    case "unfixed-crs":
      return { what: "CRs are left to fix", files: safeguard.files };
    case "unfixed-parents":
      return {
        what: "Its parents need fixing",
        more: safeguard.fixed.length === 0 ? "It would be left with none." : `To ${changes(safeguard.fixed)}.`,
      };
    case "unpushed-submodules":
      return { what: "Unpushed commits would be lost", more: "In the submodules", files: safeguard.submodules };
    case "unreviewed":
      return {
        what: "Not fully reviewed",
        more: `${capitalized(who(safeguard.reviewers))} ${have(safeguard.reviewers)} files left to read.`,
      };
  }
}
