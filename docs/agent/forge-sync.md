# Forge Sync

How Cabaret changes sync with a forge's pull requests, and what is left to build. GitHub is the first forge; "forge change" and "forge event" are the forge-neutral words (see `docs/terminology.md`).

## Design

### Forge Events Live in the Log

The log stays the source of truth: a device without forge credentials, or offline, reads everything from it. Each event in a forge change's history (a rename, a review, a merge) is recorded as one log commit.

- **Written from the event alone.** Tree, author, time, and message all come from the forge, and the commit has no parents. Every device importing the event writes the same commit, so two logs that both imported it hold it once.
- **Marked by a `forge-event` file** holding the forge's id for the event, the number of its forge change and its place among those of its second, beside `actions.jsonl`. A commit with that file and parents is refused.
- **Joined by a commit taking no actions**, whose parents are the log's head and the new event commits. Joins differ between devices and carry nothing to disagree about.
- **One commit per event, never a batch.** A batch depends on what one poll happened to see, so two devices' batches would overlap without git knowing.

### Ordering Uses No Clocks Across the Boundary

Among commits ready to fold, forge events go last, and are ordered among themselves by the forge's own time, then by their place in its history, since it tells time in seconds. Those of one second imported before their place was recorded fold by hash.

- A local write folds after exactly the forge events it descends from, through a join.
- A forge event beats any local write that had not seen it.

So for a field written from both sides, the value is the latest forge event's unless a local write has seen that event, in which case the local write wins and is waiting to be pushed. Outbound sync needs no record of what was sent: push when the folded value differs from the latest forge value. A local edit made without seeing a newer forge event loses silently.

What Cabaret itself did on the forge is the exception, being no news. The import that first records an app's event has the commit joining it retake what was written here since the forge last set the same thing, where the event says back any of that: an archiving, a title or a parent. So a change archived, then unarchived before its closing is imported, stays unarchived and is reopened. An app opening a pull request undoes nothing written here at all, who the change is up for review by included. GitHub says which accounts are apps, and an app doing what nothing here had said, as a merge queue does, still wins, as does any merge. The description has a rule of its own, below.

### Everyone Is the Bridge

Any device whose repository sets `cabaret.forge.sync` to anything but `off` (`cab config forge-sync set import`) and has a forge credential imports during `cab sync`. It is off by default, so that one device, such as a headless `cab sync` run by a bot, can import for everyone through the logs. Identical event commits make any number of importers safe, so a solo user, a small team, and a bot are the same code. Actions the forge attributes to a person (an approval, a comment) can only be pushed by that person's own device.

### Linkage

Every imported commit carries its forge event id. Nothing links a local write to the event the forge made of it; single-value fields do not need it. Objects that would otherwise appear twice once imported back (comments, review bodies) will need a marker stored in the object on the forge.

## Decisions

- Every open pull request whose head branch is on origin is imported. Pull requests from forks are skipped.
- The change is the one named for the head branch. Of several pull requests from one branch, the change exports to the one with the highest number, and is compared with that one alone.
- Whoever a person asks to review becomes an owner, as does whoever reviews unasked; there is no separate reviewer concept. Whoever an app asks does not, nor by reviewing, and nor does its withdrawing the request remove an owner: the app that syncs asks for whoever the change already asks, and what it asked must not come back as ownership. GitHub says who made each request.
- Whoever GitHub asks for `CODEOWNERS` does not either, until they review: it asks everyone a rule names, of whom any one will do, and obligations are what hold a change for them. It asks in the name of whoever opened the pull request or marked it ready, and says that it was for `CODEOWNERS` only of a request still pending. So the request is imported as an event without actions while that can be told; one first imported after its review makes an owner, as the review does anyway.
- An approval reviews every file as the head it was made at had them, and endorses; "changes requested" and a dismissal remove the endorsement. So a forge account owes review of files like any reviewer, a commit after its approval leaves it files again, and approving again reviews them. The review is one action naming the commit, not a mark per file, since which files the approver has review of is the log's to say and an event is written from the forge alone. An approval of a commit origin no longer has only endorses.
- Whoever opened a pull request is its change's forge author, who owes no review of its files: GitHub lets nobody approve their own. An app that opened one did so for a change's owners, so is neither its forge author nor an owner.
- A draft is `reviewing: none` and not endorsed by its author; ready is `reviewing: owners` and endorsed by its author, whom GitHub does not let approve it. So opening a pull request ready, or marking a draft ready, endorses as the author, and converting to draft unendorses. A log that imported an event before it carried its endorsement holds it without.
- The base branch is the change's parent, whether a person changed it or GitHub did on deleting the old one. A change with several parents gets no pull request.
- Merged and closed both archive, but for a permanent change, which stays open. Opening a pull request unarchives, as reopening one does, since an earlier one from the same branch may have been closed. A merge also records the land, as landing here does: the head merged, the merge base of that head and what the base branch was at, and the commit the merge left. All three are the forge's, the merge base asked of it rather than computed here, so every device writes the same event.
- A pull request is opened when review is requested, by a device of one of the change's owners or one that exports for everyone, once the change adds something to its parent.
- Archiving a change closes its pull request, and unarchiving it reopens that one. Whoever exports first pushes the change's tip to origin's branch: the closing is recorded as leaving the change where that branch is, which short of the tip would read as the change having been pushed past, and GitHub reopens nothing whose branch is gone. The sync that does either imports it, so that what is written here next is written knowing of it.
- A merged pull request cannot be reopened, so a change with more work after its merge, permanent or unarchived, is opened another, as any change is.
- Only archiving or unarchiving done in Cabaret is exported. A branch can have several pull requests, and one being merged or closed archives the change without a word about the others; and a permanent change stays open when its pull request is closed on GitHub, which is not to be undone.
- Landing a change that has a forge change asks GitHub to merge its pull request by a merge commit worded as a land here words one: the title over the description and the `Change:` trailer. GitHub drops the message's final newline, which is the one difference. Landing syncs first, so origin has what is being landed, names the head it expects, so a push that raced it is refused, and syncs after, which imports the merge.
- Where the pull request's base branch has a merge queue, landing enqueues it instead, again naming the head it expects, and reports the land as queued. The sync that follows the queue's merge imports it like any other.
- A merge queue taking a pull request and dropping it are events: the change is queued, or dropped with GitHub's reason, such as `failed_checks`. GitHub also removes what it merges, with the reason `merged`, sometimes a second before the merge's own event; that removal records nothing, the merge saying it better. A queued change's next step is to wait on the queue, ahead of anything else it lacks, since the queue lands or drops it regardless.
- The import that first records a merge has the parent record it too, which is how the parent's page lists it. It also carries review into the parent as landing here does, from what the base branch was at when it took the merge. Pull requests are imported least recently changed first, so that several merged between syncs are carried in turn.
- A pull request opened by a sync is imported by that sync, so the change knows of its forge change before anything lands it.
- A merge whose commit does not take the head as its second parent is a squash or a rebase. It is recorded as any land is, with that commit, and the sync that first learns of it says so (`Synced::squashed`). Changes built on it fix their parents and rebase as after any land, meeting its work again under the new commit.
- Identities imported from GitHub are `github:<login>` and are never mapped to an email while importing, which would make devices write different commits.
- The token is `GITHUB_TOKEN`, else `gh auth token`, else the password git's credential helpers give for `https://github.com`.
- A pull request's body is the change's description. GitHub shows its edit history (`userContentEdits`) to people but not to apps, so only the body as it stands is read, with when and by whom it was last edited. The latest edit is an event that sets the description, its id made from the pull request's and the time; opening carries the body only while nobody has edited it. Texts that came and went between two imports are never seen.
- Importing puts the latest newly imported body in the description, unless the log has held that text before: that is GitHub saying back what was exported, and must not undo a later edit made here. So a body cleared on GitHub is not cleared here, every log having held an empty description.
- Exporting sets a pull request's body to the description whenever the two differ, conflict text included, and opens one with it.
- The log stays strict: a device that meets an action it does not know must update.
- The review check is a commit status, `cabaret/review`, on the head of each open pull request: success once nothing of review would keep its change from landing, pending with what is left while something would, failure for broken obligations, and error with the reason for a change that cannot land at all. It says only what the logs say, so it is the same whichever device posts it, and it leaves out what is the lander's alone, such as owning the change.
- A device posts it only where the repository sets `cabaret.forge.check` (`cab config forge-check set true`), apart from `cabaret.forge.sync`, so that it can be posted beside an import that exports nothing.
- Nothing is kept of what was posted: each sync asks GitHub for every open pull request's head and what the check says there, and posts where that differs. A head the change's branch is not at is left alone, its review being of other commits; the sync that brings the branch level posts.
- A draft is posted none until it is ready, since nobody waits on its review. One that already has the check, having been ready before, has it kept right, so that marking it ready again brings back nothing stale.
- A sync posts at most eight: first where the check says something else, then where it says nothing yet, each on the most recently changed pull requests first. It stops early if GitHub says it has had too many; later syncs post the rest. GitHub takes 500 such writes an hour, so a server syncing every minute stays under that, and fills in a repository of a thousand open pull requests in a couple of hours. Being limited does not fail the sync, whose other work is done by then.

## Built

- The fold rule and the `forge-event` marker, in `crates/lib/src/transaction/log.rs`.
- `Cabaret::import_forge_events`, which writes and joins event commits and skips events the log already holds.
- `cabaret-forge`, whose `github` module holds the GraphQL query for a pull request's history, lenient response types, and the reading of that history as events. Opening is synthesized under the pull request's own id, since GitHub keeps no event for it.
- `github::GitHub`, the client: it lists pull requests by last update over REST, and fetches one pull request's history over GraphQL a page at a time. It uses the `curl` crate gix already builds, so it adds no dependencies and nothing is async.
- The import in `cab sync`, after origin's logs are merged and before anything is pushed: it lists the pull requests changed since the time kept in git config as `cabaret.forge.imported` (those open, the first time), and imports the history of each that is not from a fork and is either open or already has a log. Unless `cabaret.forge.sync` asks for it, without a GitHub origin, or without a token it does nothing.
- `Cabaret::forge_exports`, which says what exporting would do without doing it: close the forge change of each change archived here, and for each open change with one parent, open its forge change once it is up for review, or bring that forge change's title, parent and description level with it, reopening it if the change was unarchived here. Those are your changes alone under `import-export`, and otherwise everyone's, being the most that turning export on could do. It compares the change with `Metadata::forge`, the fold of its forge events alone. `cab sync --dry-run` lists it.
- `Cabaret::review_left`, the safeguards on review that landing checks, for whoever asks; `Cabaret::review_check`, which words them as a commit status; and the posting in `cab sync`, last of all.
- The export in `cab sync`, after pushing: it carries out `forge_exports` against GitHub, opening, closing or reopening a pull request, or editing its title, base and body. It is off unless the repository sets `cabaret.forge.sync` to `import-export`, for a device exporting its owner's changes, or `import-export-all`, for one exporting everyone's, since it writes where people who do not use Cabaret will see.

## Remaining

1. **Outbound approval.** Endorsing approves, with the endorser's own token.
2. **The check on merge queue candidates.** A queue's merge group commit needs the verdict of its pull request.
3. **Who has how many files left**, in the check's description, which names reviewers only.

## Open Questions

- **Obligations naming emails miss approvals from logins.** Until a person's identities are linked (`monorepo-deployment.md`), a `github:<login>` approval meets only what names that login.
- **A change exported with a person's own token** has them as its forge author, so they owe no review of it, where a change they kept to Cabaret would ask them.
- **Events imported before these rules** stay as they were recorded: importing skips an event the log holds.
- **Base changes do not strictly replace parents.** An event can only remove the old base and add the new one, so a parent added only in Cabaret survives.
- **Cost of the check.** Listing heads is one GraphQL request per hundred open pull requests, every sync.
- **Cost of polling.** Listing is one REST request per sync and each imported pull request one GraphQL request, one after another; neither is conditional yet, though REST lists support `ETag`s.
- **A sync fails when the forge does.** An error from GitHub, a rate limit included, fails the whole sync before it pushes.
- **Paging is untested.** No recorded pull request has more than one page of events.
- **A per-repository setting** saying a dedicated bridge exists, so other devices stop polling.
- **What a person's own token exports** is, to GitHub, that person's doing, so still undoes what was written before it was imported. Only a repository exported by an app is free of that.
- **A renamed login** changes the identity an old event imports under.
- **Surfacing a local edit that lost** to a forge event.
- **Draft does not export.** Setting `reviewing: none` leaves a pull request ready for review.
- **A pull request GitHub will not reopen**, as when its branch was rewritten while it was closed, fails every sync that exports until someone opens another or archives the change.
- **Deleted head branches.** GitHub may delete the branch on merge, leaving a log without a branch.
- **Comments**, and the other objects that need outbound linkage.
