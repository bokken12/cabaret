# Monorepo Deployment

What it takes for Cabaret's first real deployment: one company monorepo whose engineers mostly stay on GitHub while some move to Cabaret. `open-questions.md` names this audience as the one Cabaret must work for end to end next. This doc covers the obstacles, how each is to be met, and the order of work. Decisions it relies on are in `open-questions.md` and `forge-sync.md` and are not repeated here.

## The Target

Rough scale of the repository the plan is measured against:

- About 100k commits, 9k branches and 1,100 open pull requests.
- Submodules, including vendored third-party trees.
- Clones that are partial (`--filter=blob:none`), with several worktrees from one clone. This is how at least one engineer works, and is assumed common.
- Assumed: trunk branch protection and required CI checks on GitHub.
- Most of its users will never install Cabaret.

## Shape of the Deployment

- **One bridge.** A headless `cab sync` on a server is the only device that talks to GitHub: it imports every pull request's history into the logs and exports Cabaret's changes as pull requests. `cabaret.forge.sync` makes forge sync opt-in (`forge-sync-opt-in`), so the server sets `import-export` and nothing else sets anything. Users sync with origin alone and see GitHub through the logs.
- **GitHub stays the system of record for those not on Cabaret.** A Cabaret change up for review is an ordinary pull request to everyone else, and their approvals and comments come back as endorsements and comments (`open-questions.md`: forge accounts only endorse).
- **Cabaret users adopt alone.** Nothing about one engineer's use of Cabaret may need a teammate to act, or show them anything unusual on GitHub.

## Challenges

### Initial Import

Importing every open pull request is the first thing the bridge does, and was 15 minutes run serially. Fetching histories 16 at a time (`forge-import-concurrent`) brought it to 74 seconds; later syncs are about 4 seconds of fetch plus a few of import. That is good enough to deploy.

Left open: paging is still untested (`forge-sync.md`), and 1,100 pull requests will include some with more than one page of events. One failing pull request, or a rate limit, fails the whole sync before it pushes, which a bridge cannot afford: a failed import should skip that pull request and be retried next sync.

### User Devices Must Not Need GitHub

The single-bridge plan breaks wherever a user's device still calls GitHub:

- **Landing.** `land_through_forge` asks GitHub to merge from the lander's device, with their token. Landing could instead be recorded as a request in the log, which the bridge carries out and imports. That costs latency on landing, and needs the bridge to act for the lander. A token on the user's device remains an option for those who have one.
- **Outbound approval.** Endorsing is meant to approve on GitHub with the endorser's own token (`forge-sync.md`, Remaining). From the bridge it would approve as the bridge's account, which branch protection may not count. Leaning: approve from the user's device when it has a token, and otherwise leave the pull request unapproved and land through Cabaret's own rules, which needs branch protection to allow it (below).
- **Exporting as the user.** Pull requests the bridge opens are authored by its account, not the change's creator. GitHub users then see the bot as the author and request review from it. Leaning: accept this for the trial, and say who the change's owners are in the pull request body.

### Identity

A Cabaret user is an email, and the same person on GitHub is `github:<login>`. There are no aliases (`open-questions.md`), so someone who opens a pull request on GitHub and then works on it from Cabaret adds their email as an owner. This is the expected case for every early adopter, because each has a backlog of pull requests already open. Without anything more, each of those shows its author twice and asks both to endorse.

Options: a one-time `cab` command that adds your email as owner to every open change whose forge author is your login, and the trial treats that as setup. This keeps aliases out of the model.

### Partial Clones and Worktrees

A `blob:none` clone has no blobs it has not checked out. Home, diffs and conflict search read blobs Cabaret assumes are local and fail when they are not. gix does not fetch from a promisor remote on demand.

Options: require a full clone for the trial (simplest, 17 minutes once); fetch missing blobs in a batch before any read that walks trees, which is the right fix and needs a list of the blobs first; or shell out to `git` for the missing objects. Leaning: full clone first, batch fetch soon after, since engineers will not keep two clones.

Several worktrees sharing one clone is close to what Cabaret's workspaces already are, but Cabaret's workspaces are its own. A user who already has worktrees needs to either adopt them as workspaces or keep them off Cabaret's changes.

### Submodules

Gitlinks in a tree point at commits in another repository. Home and diff try to read them as objects and fail. A workspace with a modified submodule is refused outright (`workspace.rs`).

Plan: treat a gitlink as an opaque file whose content is its commit id, everywhere a tree is walked. Its diff is the old and new id. Reviewing what a bump brings in is not attempted.

### Branches the Changes Need

A change's parent, such as `main` or a release branch, must be a local branch, but sync does not create one from origin. So an imported change whose base is any branch the user has not checked out is broken on arrival. Sync should create the local branch for every parent of a change it holds, and follow origin for those with no local work (question 23 in `open-questions.md`).

### Scale of Home

Home computes state for every change to find the relevant ones (`performance.md`). With 1,100 open changes it took 5.8 seconds cold and 0.4 warm on a nearly empty page. That is acceptable warm and should not regress as more is shown. Known growth:

- Review left on landed changes is found by scanning every landed change (question 5), which grows with the repository's history.
- Review diffs need a merge per reviewer and revision pair (question 26), not yet measured here.
- Refs: 9k branches plus a log per change. Dead logs are never cleaned up (question 18), and imported pull requests add a log each.

Plan: measure each on the target before optimising. The cache by ref is the main lever. Home should show what it has and fill in the rest, as `performance.md` allows.

### Workspaces

A workspace per change multiplies checkout size, dependency installs and build caches (question 25). On this repository a fresh checkout is minutes, not seconds. The trial can work without it, since log-only actions no longer need a workspace and review needs only diffs. Before anyone writes code through Cabaret daily, workspaces need to be reused across changes or cloned copy-on-write.

### Branch Protection and Landing

The trunk is protected and needs CI checks. Landing through the forge (question 14) already asks GitHub for the merge, which respects both. Left open:

- A merge GitHub holds for checks, or a merge queue, is currently taken as a refusal. The land should instead be left pending and recorded when the merge is imported.
- If the repository allows only squash, landing squashes, which Cabaret supports and discourages. The repository's settings decide the trial's experience of stacks more than anything in Cabaret.
- Required approvals count GitHub approvals only. Cabaret's endorsements from users without a token reach GitHub as nothing, so a change reviewed wholly in Cabaret cannot merge. Either such reviewers keep a token, or the bridge's account is allowed to bypass, and Cabaret's own rules stand in for review. The second is a decision for the repository's admins, not for Cabaret.

### Obligations

The repository may already use `CODEOWNERS`. Cabaret neither reads nor writes it. A reviewer GitHub requests through it becomes an owner as a forge account, which only endorses. So the trial runs with no `.cabaret/` obligations at all, and GitHub's own requests stand in. Obligations are added for a team once that team uses Cabaret, and the two coexist for as long as some of the team is on GitHub.

### Visibility to Others

Export writes where people who do not use Cabaret will see it. Anything odd it does, such as a body rewritten with conflict text, or a base flipping during a rebase, reaches the whole company. Before export is turned on for the repository, it should run against a sandbox repository with the same branch protection, and the bridge should be able to export only the changes of users who have opted in.

## Steps

In order. Each step is a change or a small stack.

1. **Land forge sync opt-in and concurrent import** (`forge-sync-opt-in`, `forge-import-concurrent`).
2. **Make import robust.** Skip and retry a pull request that fails instead of failing the sync; test paging against a pull request with more than one page of events.
3. **Read gitlinks as opaque**, in home, diff and conflict search. Allow a workspace whose submodules are unchanged.
4. **Create local branches for parents** during sync.
5. **Run the bridge**: a server holding a full clone, `cabaret.forge.sync = import`, on an interval. Import only at first, so nothing is written to GitHub.
6. **Read-only trial.** A few engineers use home and review diffs from a full clone, with no forge credentials. Measure home, review diffs and ref counts on the real data.
7. **Claim existing pull requests**, the command that adds your email as an owner where your login is the forge author.
8. **Decide how landing and approval leave a device** without a token: a land request carried out by the bridge, or a token on the device. This is the decision the rest of deployment most depends on.
9. **Export, in a sandbox first**, then for opted-in users on the real repository, with the bridge at `import-export`.
10. **Batch-fetch missing blobs**, so partial clones work.
11. **Reusable or copy-on-write workspaces**, before Cabaret is used to write code daily.
12. **Obligations** for the first team to adopt fully.

## Open Questions

- Who runs the bridge, where its token comes from, and what its account may bypass.
- Whether a land request in the log is a new action, and how a lander learns that the bridge refused it.
- How a user notices the bridge has stopped, given that their home would only grow stale. Home already says when it last synced, but that is the device's sync, not the bridge's import.
- Whether exported pull requests should be authored by a GitHub App rather than a user account, which changes rate limits and what branch protection can be told to trust.
