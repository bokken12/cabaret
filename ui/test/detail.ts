import type { ChangeId, Detail, Identity, RevisionId } from "../src/api.generated";

/** A change by alice with parent main, but for `facts`. */
export const detail = (facts: Partial<Detail>): Detail => ({
  viewer: "alice" as Identity,
  synced: { kind: "alone" },
  trunk: "main" as ChangeId,
  change: "change" as ChangeId,
  land: null,
  title: null,
  description: null,
  archived: false,
  landed: null,
  permanent: false,
  reviewing: "none",
  parents: [{ id: "main" as ChangeId, title: null }],
  tip: "tip" as RevisionId,
  bases: [],
  reviewers: [],
  files: 3,
  left: 0,
  lands: { latest: [], earlier: false },
  now: null,
  ...facts,
});
