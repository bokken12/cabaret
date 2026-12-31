// Generated from crates/api by `pnpm generate`.

/**
 * One call into the core, as whoever submitted it, displayed as forms name it.
 */
export type Action = { "kind": "mark", change: ChangeId, land: RevisionId | null, tip: RevisionId, paths: RepoPaths, } | { "kind": "endorse", change: ChangeId, } | { "kind": "unendorse", change: ChangeId, } | { "kind": "rebase", change: ChangeId, } | { "kind": "land", change: ChangeId, } | { "kind": "setReviewing", change: ChangeId, reviewing: Reviewing, } | { "kind": "archive", change: ChangeId, } | { "kind": "unarchive", change: ChangeId, } | { "kind": "setPermanent", change: ChangeId, permanent: boolean, } | { "kind": "addParent", change: ChangeId, parent: ChangeId, } | { "kind": "removeParent", change: ChangeId, parent: ChangeId, } | { "kind": "fixParents", change: ChangeId, } | { "kind": "addOwner", change: ChangeId, owner: Identity, } | { "kind": "removeOwner", change: ChangeId, owner: Identity, } | { "kind": "createChild", change: ChangeId, title: string, } | { "kind": "createParent", change: ChangeId, title: string, } | { "kind": "setTitle", change: ChangeId, title: string | null, } | { "kind": "setDescription", change: ChangeId, description: string | null, };

export type ChangeId = string & { readonly is: "ChangeId" };

/**
 * Where a change is checked out on this device.
 */
export type CheckedOutAt = { 
/**
 * From the directory workspaces are laid out in, when under it.
 */
path: string, state: WorkspaceState, };

/**
 * A change with what of it concerns the viewer; one of which nothing does is there as an ancestor.
 */
export type Concern = { change: ChangeId, 
/**
 * The land it is shown as left by, being one it has since moved on from.
 */
land: RevisionId | null, title: string | null, archived: boolean, owners: Array<Identity>, 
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
export type Concerns = { viewer: Identity, synced: Freshness, 
/**
 * The parent of a new change unless told otherwise.
 */
trunk: ChangeId, 
/**
 * By id, each as it now is before as lands left it.
 */
changes: Array<Concern>, };

/**
 * Create a change titled `title`, passing the safeguards in `allow` should they refuse it.
 */
export type Create = { title: string, place: Place, allow: Array<SafeguardKind>, };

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
complete: boolean, };

/**
 * When this repository was last level with origin.
 */
export type Freshness = { "kind": "alone" } | { "kind": "never" } | { "kind": "at", at: number, };

/**
 * Every open change.
 */
export type GetChanges = Record<symbol, never>;

/**
 * The changes that concern the viewer.
 */
export type GetConcerns = Record<symbol, never>;

export type Identity = string & { readonly is: "Identity" };

/**
 * A change with what a sentence calls it: its title, quoted, or its id when it has none.
 */
export type NamedChange = { id: ChangeId, title: string | null, };

/**
 * The first thing standing between a change and landing, in the order they must be resolved.
 */
export type NextStep = { "kind": "unarchive" } | { "kind": "addCode" } | { "kind": "fixParents" } | { "kind": "resolveConflicts", files: Array<RepoPath>, } | { "kind": "resolveParentConflicts", parents: Array<ChangeId>, } | { "kind": "rebase", parents: Array<ChangeId>, } | { "kind": "fixObligations", broken: { [key in RepoPath]: string }, } | { "kind": "sync" } | { "kind": "fixCrs", asked: Array<Identity>, } | { "kind": "requestReview" } | { "kind": "review", reviewers: Array<Identity>, } | { "kind": "addOwners" } | { "kind": "endorse", owners: Array<Identity>, } | { "kind": "landParents", parents: Array<ChangeId>, } | { "kind": "land", into: ChangeId, } | { "kind": "queued", into: ChangeId, } | { "kind": "landAgain", into: ChangeId, reason: string | null, };

/**
 * A change that can be the parent or the child of others.
 */
export type OpenChange = { change: ChangeId, title: string | null, parents: Array<ChangeId>, };

/**
 * Do `action`, passing the safeguards in `allow` should they refuse it.
 */
export type Perform = { action: Action, allow: Array<SafeguardKind>, };

export type Performed = { "kind": "done" } & Done | { "kind": "refused", safeguards: Array<Safeguard>, };

/**
 * [`cabaret_lib::Place`], as the UI gives it.
 */
export type Place = { "kind": "childOf", parents: Array<ChangeId>, } | { "kind": "parentOf", child: ChangeId, };

export type RepoPath = string & { readonly is: "RepoPath" };

/**
 * Some files, never none, as a napi enum can hold them.
 */
export type RepoPaths = Array<RepoPath>;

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

export type What = { "kind": "review", files: number, } | { "kind": "endorse" } | { "kind": "fixCrs" } | { "kind": "nextStep" };

export type WorkspaceState = "clean" | "uncommitted" | "missing";

/** Everything the core can be asked, by name. */
export type Calls = {
  changes: { request: GetChanges; response: Array<OpenChange> };
  concerns: { request: GetConcerns; response: Concerns };
  create: { request: Create; response: Performed };
  perform: { request: Perform; response: Performed };
};
