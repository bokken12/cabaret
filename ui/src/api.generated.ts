// Generated from crates/api by `pnpm generate`.

/**
 * One call into the core, as whoever submitted it.
 */
export type Action = { "kind": "mark", change: ChangeId, land: RevisionId | null, tip: RevisionId, paths: Array<RepoPath>, } | { "kind": "endorse", change: ChangeId, } | { "kind": "unendorse", change: ChangeId, } | { "kind": "rebase", change: ChangeId, } | { "kind": "land", change: ChangeId, } | { "kind": "setReviewing", change: ChangeId, reviewing: Reviewing, } | { "kind": "archive", change: ChangeId, } | { "kind": "unarchive", change: ChangeId, } | { "kind": "setPermanent", change: ChangeId, permanent: boolean, } | { "kind": "addParent", change: ChangeId, parent: ChangeId, } | { "kind": "removeParent", change: ChangeId, parent: ChangeId, } | { "kind": "fixParents", change: ChangeId, } | { "kind": "addOwner", change: ChangeId, owner: Identity, } | { "kind": "removeOwner", change: ChangeId, owner: Identity, } | { "kind": "setTitle", change: ChangeId, title: string | null, } | { "kind": "setDescription", change: ChangeId, description: string | null, };

export type AddedCr = { path: RepoPath, 
/**
 * Counted from one.
 */
line: number, text: string, 
/**
 * Nobody, for a role without people.
 */
asked: Array<Identity>, };

export type ChangeId = string & { readonly is: "ChangeId" };

/**
 * One file-level difference a change presents.
 */
export type ChangedFile = { "kind": "Added", path: RepoPath, } | { "kind": "Deleted", path: RepoPath, } | { "kind": "Modified", path: RepoPath, } | { "kind": "Renamed", from: RepoPath, path: RepoPath, } | { "kind": "Copied", from: RepoPath, path: RepoPath, };

/**
 * Where a change is checked out on this device.
 */
export type CheckedOutAt = { 
/**
 * From the directory workspaces are laid out in, when under it.
 */
path: string, state: WorkspaceState, 
/**
 * Whether it is the one the asker has open.
 */
here: boolean, role: WorkspaceRole, };

/**
 * A change with what of it concerns the viewer; one of which nothing does is there as an ancestor.
 */
export type Concern = { change: ChangeId, 
/**
 * The land it is shown as left by, being one it has since moved on from.
 */
land: RevisionId | null, title: string | null, archived: boolean, owners: Array<Identity>, 
/**
 * Whether the viewer has endorsed it.
 */
endorsed: boolean, 
/**
 * Those of its parents that are changes, each among [`Concerns::changes`] as it now is.
 */
parents: Array<ChangeId>, 
/**
 * What the viewer is to do about it.
 */
task: Task | null, 
/**
 * What there is to do about it next, whoever is to, where the viewer is one of its owners and it is not done
 * with.
 */
shepherding: Shepherding | null, 
/**
 * How many `CR`s it adds that ask the viewer.
 */
asking: number, 
/**
 * How many `CR`s it adds that the viewer wrote for others to act on.
 */
awaited: number, workspace: CheckedOutAt | null, };

/**
 * The changes that concern `viewer`, and every ancestor of those.
 */
export type Concerns = { viewer: Identity, version: Version, 
/**
 * The parent of a new change unless told otherwise.
 */
trunk: ChangeId, 
/**
 * By id, each as it now is before as lands left it.
 */
changes: Array<Concern>, };

/**
 * A line opening a conflict left in a file, as a conflicting merge writes.
 */
export type ConflictMarker = { path: RepoPath, 
/**
 * Counted from one.
 */
line: number, };

export type Contents = { "kind": "binary" } | { "kind": "large" } | { "kind": "text", 
/**
 * Empty where the file is not on this side.
 */
before: string, after: string, 
/**
 * How they differ, as the hunks of a unified diff.
 */
hunks: string, 
/**
 * Those of `after` that the change adds, rather than has from its parents, in line order.
 */
crs: Array<DiffedCr>, };

/**
 * How a [`Cr`] stands to whoever reads it.
 */
export type CrStanding = "yours" | "others" | "later";

/**
 * Create a change titled `title`, passing the safeguards in `allow` should they refuse it.
 */
export type Create = { title: string, place: Place, allow: Array<SafeguardKind>, };

/**
 * A change as it now is, or as a land left it.
 */
export type Detail = { viewer: Identity, version: Version, 
/**
 * The parent of a new change unless told otherwise.
 */
trunk: ChangeId, change: ChangeId, land: RevisionId | null, title: string | null, description: string | null, archived: boolean, 
/**
 * The commit that landed it, if it has not moved on from there.
 */
landed: RevisionId | null, permanent: boolean, reviewing: Reviewing, parents: Array<NamedChange>, tip: RevisionId, bases: Array<RevisionId>, reviewers: Array<Reviewer>, 
/**
 * How many files it changes.
 */
files: number, 
/**
 * How many of those the viewer has left to review.
 */
left: number, 
/**
 * The changes landed in it.
 */
lands: Landed, 
/**
 * `None` for a change as a land left it, which nothing changes.
 */
now: Now | null, };

/**
 * The three diffs of a change: `Diff` from its base to its tip, `Review` from the merge of its
 * bases with what the reviewer last marked reviewed to its tip, and `Workspace` from its tip to
 * what the workspace holding it has on disk.
 */
export type DiffView = "diff" | "review" | "workspace";

/**
 * How a view diffs some of its files.
 */
export type Diffed = { 
/**
 * The tip they were diffed at, which is what reading them reviews.
 */
tip: RevisionId, bases: Array<RevisionId>, files: Array<DiffedFile>, };

/**
 * A `CR` in a file as it now is.
 */
export type DiffedCr = { 
/**
 * Counted from one.
 */
line: number, 
/**
 * Where on the line it is, in UTF-16 code units.
 */
marker: { start: number, end: number, }, standing: CrStanding, };

export type DiffedFile = { file: ChangedFile, contents: Contents, };

/**
 * What an action came to.
 */
export type Done = { 
/**
 * In a line, for whoever asked.
 */
report: string, 
/**
 * The change it made, to be shown instead of where it was asked from.
 */
created: ChangeId | null, 
/**
 * Whether what follows from it may go ahead, rather than wait for conflicts or a queue.
 */
complete: boolean, 
/**
 * The change whose own workspace it left with nothing more to do.
 */
idle: Idle | null, };

/**
 * The files a view diffs.
 */
export type Files = { 
/**
 * The tip they were diffed at, which is what reading them reviews.
 */
tip: RevisionId, 
/**
 * What the workspace had saved, where that is what is diffed: what discarding any is to lose.
 */
saved: RevisionId | null, files: Array<ListedFile>, };

/**
 * When this repository was last level with origin.
 */
export type Freshness = { "kind": "alone" } | { "kind": "never" } | { "kind": "at", at: number, };

/**
 * `change` as it now is, or as the land that the commit `land` made left it.
 */
export type GetChange = { change: ChangeId, land: RevisionId | null, };

/**
 * Every open change.
 */
export type GetChanges = Record<symbol, never>;

/**
 * The changes that concern the viewer.
 */
export type GetConcerns = Record<symbol, never>;

/**
 * How `view` diffs some files of what [`GetChange`] has, those that it does.
 */
export type GetDiff = { change: ChangeId, land: RevisionId | null, view: DiffView, paths: Array<RepoPath>, };

/**
 * The files `view` diffs of what [`GetChange`] has.
 */
export type GetFiles = { change: ChangeId, land: RevisionId | null, view: DiffView, };

/**
 * Whether what was read of `change`, or of every change, is still as it was. Pages ask often.
 */
export type GetLatest = { change: ChangeId | null, };

/**
 * Everyone who has had a part in a change.
 */
export type GetPeople = Record<symbol, never>;

export type Identity = string & { readonly is: "Identity" };

export type Idle = { change: ChangeId, 
/**
 * Whether the asker has the workspace open.
 */
here: boolean, };

/**
 * One land of a change into another, as the commit that landed it tells of it.
 */
export type Land = { change: ChangeId, 
/**
 * The commit that landed it.
 */
commit: RevisionId, 
/**
 * The change's title then, or its id without one.
 */
title: string, };

export type Landed = { 
/**
 * Latest first.
 */
latest: Array<Land>, 
/**
 * Whether earlier ones were left out.
 */
earlier: boolean, };

/**
 * How things stand, for whoever has read them before.
 */
export type Latest = { version: Version, synced: Freshness, };

export type LeftLand = { land: Land, files: number, };

/**
 * The lines a file's diff adds and removes, counted as its unified diff shows them.
 */
export type LineCounts = { "kind": "binary" } | { "kind": "text", added: number, removed: number, };

/**
 * A file a view diffs, with its lines counted unless there were too many files to.
 */
export type ListedFile = { file: ChangedFile, lines: LineCounts | null, };

/**
 * A change with what a sentence calls it: its title, quoted, or its id when it has none.
 */
export type NamedChange = { id: ChangeId, title: string | null, };

/**
 * The first thing standing between a change and landing, in the order they must be resolved.
 */
export type NextStep = { "kind": "unarchive" } | { "kind": "addCode" } | { "kind": "fixParents" } | { "kind": "resolveConflicts", files: Array<RepoPath>, } | { "kind": "resolveParentConflicts", parents: Array<ChangeId>, } | { "kind": "rebase", parents: Array<ChangeId>, } | { "kind": "fixObligations", broken: { [key in RepoPath]: string }, } | { "kind": "sync" } | { "kind": "fixCrs", asked: Array<Identity>, } | { "kind": "requestReview" } | { "kind": "review", reviewers: Array<Identity>, 
/**
 * Owners with none left, who can endorse it meanwhile.
 */
endorsers: Array<Identity>, } | { "kind": "addOwners" } | { "kind": "endorse", owners: Array<Identity>, } | { "kind": "landParents", parents: Array<ChangeId>, } | { "kind": "land", into: ChangeId, } | { "kind": "queued", into: ChangeId, } | { "kind": "landAgain", into: ChangeId, reason: string | null, };

/**
 * Where a change stands, and what is to be done about it.
 */
export type Now = { nextStep: NextStep | null, 
/**
 * The parents whose latest commits it has yet to take.
 */
behind: Array<NamedChange>, 
/**
 * The lands since moved on from that the viewer has yet to finish reviewing, in the order they
 * were made.
 */
leftLanded: Array<LeftLand>, conflicts: Array<ConflictMarker>, 
/**
 * Those its tip adds that are to be fixed before it lands, in file then line order: not those put off for later.
 */
crs: Array<AddedCr>, 
/**
 * Nothing for a viewer elsewhere, whose workspaces these are not.
 */
placement: Placement | null, };

/**
 * A change that can be the parent or the child of others.
 */
export type OpenChange = { change: ChangeId, title: string | null, parents: Array<ChangeId>, owners: Array<Identity>, };

/**
 * Every open change, by id.
 */
export type OpenChanges = { version: Version, open: Array<OpenChange>, };

/**
 * Do `action`, passing the safeguards in `allow` should they refuse it.
 */
export type Perform = { action: Action, allow: Array<SafeguardKind>, };

/**
 * Do `action`, passing the safeguards in `allow` should they refuse it.
 */
export type PerformHere = { action: WorkspaceAction, allow: Array<SafeguardKind>, };

export type Performed = { "kind": "done" } & Done | { "kind": "refused", safeguards: Array<Safeguard>, };

/**
 * [`cabaret_lib::Place`], as the UI gives it.
 */
export type Place = { "kind": "childOf", parents: Array<ChangeId>, } | { "kind": "parentOf", child: ChangeId, };

/**
 * Whether a change is checked out on this device.
 */
export type Placement = { "kind": "checkedOut" } & CheckedOutAt | { "kind": "nowhere", 
/**
 * Whether the workspace that the asker has open could check it out, not being another change's own.
 */
switchable: boolean, };

export type RepoPath = string & { readonly is: "RepoPath" };

/**
 * Someone who owns or reviews a change.
 */
export type Reviewer = { who: Identity, owner: boolean, endorsed: boolean, 
/**
 * How many files are theirs to review or were reviewed by them, `left` included.
 */
files: number, 
/**
 * How many files they have left to review, whether or not it is yet up for review by them.
 */
left: number, 
/**
 * Whether a land waits for them to.
 */
blocks: boolean, };

/**
 * Who a change is up for review by. Owners review every file of their changes; `All` also asks
 * those its files' obligations name.
 */
export type Reviewing = "none" | "owners" | "all";

export type RevisionId = string & { readonly is: "RevisionId" };

/**
 * Any action's safeguard.
 */
export type Safeguard = { "kind": "base-moves", removed: Array<NamedChange>, } | { "kind": "broken-obligations", files: Array<RepoPath>, } | { "kind": "conflicted", files: Array<RepoPath>, } | { "kind": "few-owners", owners: number, minimum: number, } | { "kind": "impermanent-parents", parents: Array<NamedChange>, } | { "kind": "long-title", length: number, } | { "kind": "no-common-ancestor", parents: Array<NamedChange>, } | { "kind": "non-owner", you: Identity, owners: Array<Identity>, } | { "kind": "open-children", children: Array<NamedChange>, } | { "kind": "ownerless" } | { "kind": "parent-conflicted", parent: NamedChange, files: Array<RepoPath>, } | { "kind": "parentless" } | { "kind": "parent-unreviewed", parent: NamedChange, reviewers: Array<Identity>, } | { "kind": "permanent" } | { "kind": "removes-others", owners: Array<Identity>, } | { "kind": "short-id", id: ChangeId, } | { "kind": "stale-obligations", parent: NamedChange, files: Array<RepoPath>, } | { "kind": "uncommitted", workspace: string, } | { "kind": "unendorsed", owners: Array<Identity>, } | { "kind": "unfixed-crs", files: Array<RepoPath>, } | { "kind": "unfixed-parents", fixed: Array<NamedChange>, } | { "kind": "unpushed-submodules", submodules: Array<RepoPath>, } | { "kind": "unreviewed", reviewers: Array<Identity>, };

/**
 *A safeguard without its particulars, as frontends name one to allow it.
 */
export type SafeguardKind = "base-moves" | "broken-obligations" | "conflicted" | "few-owners" | "impermanent-parents" | "long-title" | "no-common-ancestor" | "non-owner" | "open-children" | "ownerless" | "parent-conflicted" | "parentless" | "parent-unreviewed" | "permanent" | "removes-others" | "short-id" | "stale-obligations" | "uncommitted" | "unendorsed" | "unfixed-crs" | "unfixed-parents" | "unpushed-submodules" | "unreviewed";

export type Shepherding = { 
/**
 * Nothing for a change that never lands.
 */
nextStep: NextStep | null, };

export type Task = { what: What, urgency: Urgency, };

/**
 * How soon a task wants the viewer, least first: by how much it holds others up.
 */
export type Urgency = "catchUp" | "chore" | "shared" | "sole" | "broken" | "asked";

/**
 * Of the refs something is read from: while they stay, so does it, but for uncommitted work.
 */
export type Version = string;

export type What = { "kind": "review", files: number, } | { "kind": "endorse" } | { "kind": "fixCrs" } | { "kind": "nextStep" };

/**
 * Something done in the workspaces of the asker's own device.
 */
export type WorkspaceAction = { "kind": "commit", change: ChangeId, paths: Array<RepoPath>, } | { "kind": "discard", change: ChangeId, shown: RevisionId, paths: Array<RepoPath>, } | { "kind": "addWorkspace", change: ChangeId, } | { "kind": "removeWorkspace", change: ChangeId, } | { "kind": "checkOut", change: ChangeId, };

export type WorkspaceRole = "main" | "dedicated" | "shared";

export type WorkspaceState = "clean" | "uncommitted" | "missing";

/** Everything the core can be asked, by name. */
export type Calls = {
  change: { request: GetChange; response: Detail };
  changes: { request: GetChanges; response: OpenChanges };
  concerns: { request: GetConcerns; response: Concerns };
  create: { request: Create; response: Performed };
  diff: { request: GetDiff; response: Diffed };
  files: { request: GetFiles; response: Files };
  latest: { request: GetLatest; response: Latest };
  people: { request: GetPeople; response: Array<Identity> };
  perform: { request: Perform; response: Performed };
  performHere: { request: PerformHere; response: Performed };
};
