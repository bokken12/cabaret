# Open Questions

Design decisions Cabaret has not yet made, and places where its docs or code pull against each other. Each entry says what is in tension, the options seen, and a lean where there is one. When a question is settled, move it to Decided with the reasoning, and remove it from here.

Questions already tracked elsewhere are not repeated: forge sync's are in `forge-sync.md`, the log format's in `log-evolution.md`.

## Decided

Nothing yet.

## Who Cabaret Is For

### 1. The first audience

Three audiences want different things, and several questions below resolve differently for each:

- **One person and their agents.** Trust is total, the forge is optional, and what matters is workspaces, review speed, and telling agent work apart.
- **A team on GitHub, partly adopted.** Forge sync is the product. Most reviewers only ever press Approve, and anything Cabaret enforces that GitHub does not is advisory.
- **A monorepo organisation.** Obligations, roles, enforcement, and performance at tens of thousands of changes are the product.

The docs argue for the third, the code serves the first, and forge sync is being built for the second. Which is the next one that has to work end to end?

### 2. Reviewers need push access

Review state lives in `refs/cabaret/changes/*` on origin, and reviewer comments are commits on the change's branch. Someone who cannot push to origin can neither review nor comment, and pull requests from forks are skipped on import. This rules out the usual open-source shape, where contributors and many reviewers work from forks.

- Accept it: Cabaret is for teams who share write access.
- Give each identity its own log namespace (Radicle's per-peer refs, noted in `git-merge.md`) so a fork can carry a reviewer's log.

## What Review Means

### 3. Who must review what, before obligations exist

Three statements disagree:

- `obligations.md`: owners are assigned every file and must also endorse.
- `forge-sync.md`: the intended end state is that an owner must endorse but need not review each file.
- The code: landing is refused while any owner has a file left to review, and while any owner has not endorsed.

If owners need not review files and obligations files do not exist yet, nothing requires that any line was read by anyone. If they must, a human owner of an agent's change and the agent itself both read every file, and a human reviews their own writing. The rule that seems to be wanted is about coverage rather than about each person: every changed file has been reviewed at its current revision by enough people, and separately every owner vouches for the whole.

- Does an author's own mark count toward coverage of what they wrote?
- Is "enough" one, or one other than whoever wrote that revision?

### 4. Endorsement never goes stale

An endorsement "holds however the change evolves after". A change can be endorsed, then rewritten, then landed. That is GitHub approval without "dismiss stale approvals", which is the behaviour the comparison doc criticises. It only stays safe while file review (question 3) is still demanded of someone after each new commit.

- Keep it permanent, and rely on file coverage to catch what changed.
- Pin it to a revision, like a mark, so that it lapses when the tip moves other than by a clean rebase.
- Permanent for forge approvals, which cannot say more, and pinned for Cabaret's own.

### 5. Review state after a land

`review.md` gives four cases for carrying each reviewer's state across a land. The code implements none: landing merges the branch and archives the child, and marks are untouched. Whoever reviewed the child sees its diff again in the parent.

The cases also assume the parent has review state. A root has none, and most changes land into the trunk. So for the common land:

- Where does follow review of a landed change live? `review.md` says it stays in the child, but the child is archived, and `branches.md` says an archived change's refs can be deleted.
- Is follow review then a review of an archived change, pinned at the revision it landed at?

### 6. Obligations are evaluated against which tree

A change can edit the obligations file that governs it. Reading obligations from the change's tip lets a change remove its own reviewers; reading them from its base means a change that adds a reviewer does not yet ask them.

- Lean: the base decides who must review, and the obligations file is itself a file those people review.

"Three days have passed" makes readiness depend on a clock, and on whose. It needs a named start (review requested, last commit) and that time has to come from the log.

### 7. Obligated reviewers and the forge

Forge sync turns requested reviewers into owners, on the grounds that there is no separate reviewer. Obligations create exactly that: someone who must review some files, does not own the change, and need not endorse. Once they exist:

- Does a requested reviewer stay an owner, or become an obligated non-owner?
- What does a GitHub approval from a non-owner mean? `review.md` says it reads as having reviewed everything, forever.
- Do obligations replace `CODEOWNERS`, generate it, or read it? A partly adopted team has one already, and GitHub enforces only that one.

### 8. Roles

`roles.md` is empty. Where a role's membership lives decides who may change it and whether every device agrees on it: a file in the tree is versioned and reviewed like code but changes only by landing; a log-like ref changes at once but has no reviewer.

## Identity And Trust

### 9. Readiness must be the same on every device

Aliases are local config, applied when reading. Whether a change may land depends on matching owners and obligated reviewers to those who endorsed and marked. A pull request imports its reviewer as `github:alice`; Alice endorses from her editor as `alice@example.com`. Her device knows these are one person. Nobody else's does, so they see an owner who has not endorsed.

Anything that feeds readiness has to be shared state. Options:

- A mapping file in the tree, like `.mailmap`.
- An action in some log by which an identity claims another.
- Never mix: the forge identity must act through the forge, and the email identity through Cabaret.

This may also answer the TODO in `identity.md`. With co-ownership an agent is its own owner, so aliases are no longer needed to make an agent's work yours, and what remains of them is exactly this bridging.

### 10. What enforces a blocking obligation

`assumptions.md` says users are not malicious and that protection belongs to another layer. A `mark` names its reviewer inside the action, so any writer can mark for anyone. That is consistent. But the only other layer on offer is the forge's branch protection, which knows nothing of obligations, and blocking review is described as something a change "cannot land" without.

- Advisory only: say so, and blocking and follow review differ only in what the next step nudges.
- A check: `cab` runs in CI as a required status, and reports whether the change may land. Then the check needs identities it can trust, which means signed log commits or a forge that vouches for who pushed.

### 11. Agents as owners

An agent has its own identity and owns what it creates, so it must endorse before a land. Its session may be gone by then. Importing a pull request endorses on the author's behalf; creating a change locally does not.

- Should creating a change endorse it as its creator, as the forge import does?
- Should Cabaret know that an identity is an agent, so that a rule can ask for a human? `agents.md` wants to stay neutral, and "one of these reviewers" already lets a rule name humans.

## Landing

### 12. Landing fast-forwards

`Branch::merge` fast-forwards a branch that has nothing of its own. A change rebased onto the trunk's tip, which is the usual state at land, therefore lands with no merge commit. The trunk's first-parent history then runs through the change's work-in-progress commits, and nothing in git records that a change landed, which revision it landed at, or what it was called.

`commits.md` promises that a change is what you revert and that commits are not for humans. Both lean on being able to find a change in the trunk's history.

- Lean: a land always writes a merge commit, whose message carries the change's title and description. Then `git log --first-parent` is the list of changes for anyone without Cabaret, bisecting by first parent tests one change at a time, and a landed change has one hash.

### 13. Reverting a change

Not built. Reverting a merge in git records the merge as still applied, so landing the same branch again brings nothing back until the revert is itself reverted. What is `cab`'s revert: a new change whose diff is the inverse, with the original reopened how?

### 14. Who performs the land

`cab change land` merges locally and the next sync pushes. With a protected trunk the push is refused, and the change is already archived in the log everyone else receives. Landing through the forge is listed as remaining work.

- Is the log's archive allowed to reach origin before the branch does? A land could be recorded as intended, and archived only once the parent on origin contains it.
- Does a repository choose between landing locally and landing through the forge, or is the forge always used when there is one?
- Readiness knows nothing of CI. Is that left entirely to the forge's required checks and merge queue?

### 15. Repositories that squash

Many teams require squash merges or linear history. `commits.md` says to merge where possible and to accommodate collaborators who do not. A squash on the trunk orphans every reviewed revision of the change, and each child must merge with a trunk that holds the same work under a different commit. Identical edits usually merge cleanly, but any difference conflicts in every child.

- How far does accommodation go: recognising a squash so the change archives, or also repairing its children?
- Is a squash-only repository a supported configuration or a degraded one?

### 16. Landing again

`transactions.md` says a landed change that receives more commits may be landed again. A landed change is archived, its workspace is offered for removal, and its pull request is merged and cannot be reopened. Is landing again real, or should a commit to a landed change be refused in favour of a new change?

## Changes And Their Names

### 17. A name used twice

A change is its branch name, and its log lives at a ref of that name for good. Creating `fix-typo` a year after another `fix-typo` landed would inherit the old log: archived, with old owners, marks and endorsements. The configurable prefix makes this rarer without preventing it, and collaborators who do not use Cabaret choose branch names freely.

- Refuse a name that has a log.
- Give each incarnation an id inside the log, so a new branch under an old name starts a new change.
- Move an archived change's log to a ref keyed by something else, which also serves question 18.

### 18. What archiving does

Still open in `TODO.md`. The pulls:

- Every device fetches every log, and ref count is a known cost at scale (`git-merge.md`).
- Follow review (question 5), "included changes", and reverting (question 13) all need a landed change's log and revisions to stay.
- A mark's commit takes the reviewed revision as a parent, so a log keeps every reviewed revision reachable for as long as it exists. That is the intent, but it also means a commit that was reviewed and then force-pushed away, say because it held a secret, survives on origin under the log.

Options: archived logs move to a namespace that is not fetched by default; or they are folded into one ref per period; or they stay, and reftable is required at scale.

### 19. Several parents and the forge

A change with several parents gets no pull request, so to teammates who do not use Cabaret it does not exist until its parents have coalesced. It also cannot land until then. Several parents is a headline difference from other stacking tools.

- Is the forge-side answer a pull request against one parent, with the others named in its body, or nothing?
- How often has a second parent been used in practice, and has it earned `NoCommonAncestor`, `RedundantParent`, and parent fixing?

## Comments

### 20. Where a comment lives

The docs and the video script say a comment is a `TODO` written into the code and committed to the change. The earlier editor had composed comments with their own storage. Writing comments into the code has consequences that need answers:

- A reviewer's comment is a commit, so it moves the tip and gives every other reviewer a diff to review. Removing it does so again.
- It needs a workspace for a change the reviewer may only be reading.
- Files with no comment syntax, generated files, deleted lines, and remarks about the change as a whole have nowhere to put one.
- Replies, authorship and resolution have no structure, so "is this addressed" is a text search.
- Syncing with a forge's review comments means mapping a line of code to a comment object and back, including after either side edits it.
- Does an unresolved `TODO` block a land, and whose `TODO`s count: only those added in this change?

Options: in the code only; in the log only, anchored to file and revision; or both, with the code for things to fix and the log for discussion.

### 21. Descriptions

A description is the message of the log's commits, merged three ways, not an action. It does not sync with the forge in either direction, so a pull request Cabaret opens has an empty body, which is the first thing a reviewer on the forge reads. Should a description become an action, or a file in the log commit, so that it folds and syncs like the title?

## Committing And Syncing

### 22. Commit means publish

`publish.md` leaves three options open: commit is the deliberate act of publishing; commits are automatic and a change is locked while being edited; or history is recorded locally and published separately. Background sync pushes every commit, which starts CI on each one and makes a committed secret public within seconds.

`reviewing: none` already exists and is close to the lock described there. Is the missing piece only that commits to a change not under review are not shown to reviewers, rather than a new mechanism?

### 23. A branch that diverged from origin

Sync fast-forwards in either direction and otherwise reports the branch as apart. Two people committing to one change, which co-ownership and reviewer comments make routine, diverge constantly. The append-only answer is to merge, as logs do.

- Should sync merge a diverged branch, committing conflicts as a rebase does?
- If so, two devices that merge the same pair must write the same commit, or they diverge again.

### 24. A workspace that moves under its user

Sync fast-forwards a branch and its workspace's files with it. An agent or an editor may be midway through an edit there. It is refused only when local changes would conflict. Is moving files under a running agent acceptable, or should a workspace with a live session only be told that it is behind?

## Cost

### 25. A workspace per change

Dedicated workspaces multiply checkout size and build caches by the number of open changes, and each workspace needs its own dependency install. In a large monorepo with many agents this is the first thing to run out. Sparse checkouts, copy-on-write clones, or a pool of reusable workspaces are the candidates; none is chosen.

### 26. Review diffs need a merge

A reviewer's left side is the merge of their last reviewed revision with the change's bases, per file revision marked. The home page needs to know, for every change and every reviewer, whether that diff is empty. `performance.md` says to cache by ref, but this result depends on a revision pair, and there is no measurement yet of what it costs on a large repository.
