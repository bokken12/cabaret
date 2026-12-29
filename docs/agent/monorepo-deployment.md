# Monorepo Deployment

The plan for Cabaret's first real deployment: one company monorepo, where a few engineers move to Cabaret and the rest stay on GitHub. `open-questions.md` names this audience as the one Cabaret must work for end to end next. Where the deployment revises a decision recorded there, this doc says so.

## The Repository Today

- About 100k commits, 9k branches and 1,100 open pull requests.
- A few submodules, rarely bumped, and vendored third-party trees.
- Engineers' work emails are linked to their GitHub accounts.

Branches form a chain of trunks: `stable` (the default branch), under it `alpha`, under that `qa`, and under `qa` over a hundred `integration/*` branches, mostly one per team, some per project. `release/*` branches hold shipped versions. GitHub rules forbid direct commits and force pushes on all of them, and require `CODEOWNERS` approval.

`CODEOWNERS` is about 50 rules, each a path prefix naming individuals, any one of whom may approve. Its header also sets policy it cannot enforce: every path should have at least two owners, and owners review within a business day.

The code is critical enough that `CODEOWNERS` is worth having, but it cannot tell what has already been reviewed, so the workflow is bent around it:

- Integration branches serve as pseudo-trunks. Code owners review work as it merges into one, and review is skipped as the integration branch merges into `qa` and `qa` into `alpha`.
- A set of GitHub Actions and Apps work around the rules: a comment command merging a pull request's base into its integration branch, with conflict resolutions as reviewed pull requests; a reset of an integration branch to a trunk's tip; a custom review check for `bugfix/*` branches; a check that only `integration/*`, `bugfix/*` and `ci/*` branches may target `qa` and `alpha`; and label-driven backports that cherry-pick squash commits onto release branches.
- Keeping work up to date with its trunk is hard, so it is rarely done, and hotfixes flow down badly.

All of this stands in for tracking review: reviewing work once, and carrying that review as the work moves. That is what Cabaret does.

## Shape of the Deployment

The server is infrastructure for this deployment, not part of Cabaret. It adds no behaviour of its own, only scheduling, credentials and a host for the web UI: everything it does, `cab` on a device with the same GitHub token can do, and a repository with no server works with only latency and availability lost. So the review verdict, posting it, the forge rules below, trunks and landing through the merge queue all live in the core, and the server runs them in a loop. Its code is a crate in a top-level `server/` folder of this repository, versioned and built with the core it wraps. The web UI is a frontend of its own beside `vscode/`, which the server hosts and `cab` can serve locally. Deployment configuration, such as the repository, the App's key and poll intervals, lives outside this repository, which is public.

- **A Cabaret server**, a GitHub App on a Compute Engine VM in GCP with a persistent full clone, its key in Secret Manager, reachable only over the company's Tailscale network. It talks to GitHub outbound only: it polls for changes, imports and exports pull requests (`cabaret.forge.sync = import-export-all`), posts the review check, and lands through the merge queue. Laptops never talk to GitHub on Cabaret's behalf.
- **A review check replaces `CODEOWNERS`.** The server posts a required status on every pull request. `CODEOWNERS` is removed, its rules become `.cabaret/` obligations, and the Actions above retire. Trunks still require pull requests, and force pushes stay refused everywhere.
- **Either side alone works.** Someone who only uses GitHub opens, approves and merges pull requests as now, and that satisfies what Cabaret asks of them. Someone who only uses Cabaret need not open GitHub.
- **The web UI comes after sync and the check.** Most engineers keep using git as they do now and do Cabaret's log actions in the web UI, which is also where catch-up review happens. A few people, starting with the deployment's owner, use local clients and are exempt from the branch rules. Local clients roll out slowly.

Rollback is restoring `CODEOWNERS` and its rules, which takes minutes.

## Trunks

Cabaret needs no notion of a trunk here. `stable` is a root, as Cabaret's trunk already is. `alpha` and `qa` are permanent changes, `qa`'s parent being `alpha` and `alpha`'s `stable`, so landing never archives them and they can be rebased onto their parents.

What a trunk should mean is that review owed on work landed into it is never moved into it: it stays on the change that landed, to be caught up there. `review.md`'s landing rules already give that, once they are computed as described below. Review moves from a child into its parent only for someone who had not finished reviewing the parent, and nearly nothing leaves review owed on `qa` itself: landings fast-forward those who had finished, clean rebases alter nothing, and the baseline at the switch clears what is there. What remains is rare and fair to review on `qa`: a direct commit, such as a conflict resolved while a hotfix flows down, and a new obligation whose reviewer owes `qa`'s existing work until they catch up. Until that review is done nothing lands into `qa`, since landing refuses a parent with blocking review outstanding, and the check includes that. This is intended: such commits are rare and small, so they are reviewed quickly. The same holds for an integration branch with an unreviewed direct commit.

If review piles up on `qa` in practice anyway, a log action marking a change as one review never moves into is the flag to add, like `permanent`. It cannot skip any review, so it needs no safeguard. Counting a trunk as reviewed by everyone was the alternative, and was turned down: it would let a direct commit go unreviewed.

`bugfix/*` and `ci/*` stop being special. A fix is a change whose parent is the branch it targets.

### Integration Branches

Integration branches are pseudo-trunks today only because nobody can commit to them. Cabaret has no notion of them: each becomes a permanent change, owned by its team, whose parent is `qa`, and every rule below holds for any change. Teams may well stop keeping them once review is tracked. Review is carried into it as changes land, so its landing into `qa` passes the check when the work it holds was reviewed on the way in, and a conflicted rebase is handled as on any change.

Its owners owe review only of commits made on it directly, such as fixing a conflicted rebase, and not of work landed into it. That is `review.md`'s landing rule for any change: someone who had finished reviewing the parent and has nothing to review in the child is fast-forwarded in the parent. Without it, every owner of an integration branch would owe review of everything their team landed in it.

### Landing Rules Computed When Reading

Review marks are per change, so after a land the parent's tip has moved past every mark on it, and the landed work looks new to everyone in the parent unless something says otherwise. Today `carry_review` says so by writing marks on the parent at the landed tip, but it runs only when the land runs through `cab`. A merge GitHub performs, by its button or its queue, is imported as a land with no marks, since an import is written from the event alone and these marks depend on the log's review state. In this deployment nearly every land is GitHub's, so a code owner who reviewed a feature would owe it again in the integration branch.

Instead, the landing rules are applied when review state is read. Each land is recorded in the log with the revision that landed, its bases and the commit it made, whoever performed it. Working out what someone owes on the parent, a recorded land they had finished on both sides, counting having no review there as finished, is reviewed. Local and forge lands then behave alike, imports stay written from events alone, and `carry_review`'s writes go away. The rare case of combining unreviewed work in both follows from the same reading.

In GitHub's rules, integration branches lose their pull-request requirement at the switch. They were protected because they were trusted on their way into `qa`; now the check on that landing fails if they hold anything unreviewed, and a direct push shows up as files owed review like any commit. So a conflicted rebase is fixed with a plain push, which runs CI as a push to the head of an open pull request into `qa` does, or through a push trigger for an integration branch with none. Force pushes stay refused, so nobody can erase teammates' work. `stable`, `alpha` and `qa` keep their protection until enough people have moved to Cabaret.

Nothing records today who owns which integration branch, so none are seeded: people set owners as they come to need them.

At the switch, the contents of every long-lived branch, integration branches among them, were reviewed under `CODEOWNERS` but Cabaret holds no record of it, so the server writes a baseline marking them reviewed.

### The Release Train

A release goes, roughly: `alpha` lands into `stable`; `stable` flows down into `alpha` and `alpha` into `qa`; integration branches land into `qa`; `qa` lands into `alpha`. Nothing is held back from a promotion.

- A promotion owes no review: everything in `qa` was reviewed on the way in, and review left on it stayed on the changes that landed.
- At first each step is a separate action. A single action for the whole train can follow once the order is settled.

### Flowing Down

Flowing down is rebasing a branch onto its parent.

- **Into a change**, an integration branch included, which is no longer protected against pushes, anyone can rebase. The server also does it on request, from the web UI or a comment on the change's pull request, replacing the comment command used today. It never does so of its own accord, since `qa` moves all day and every push runs CI. A conflicted rebase is committed with its conflicts (`conflicts.md`), leaving the branch conflicted as any rebase does; whoever asked fixes it with a push, and the fix is files to review for those obliged on them.
- **Into `qa` or `alpha`**, only after a hotfix, and for now only by the deployment's owner, who is exempt from the branch rules and resolves any conflict before pushing. The server does not do it, so these never hold conflicts. A resolution is a commit like any other, and those obliged on its files review it.

A clean merge alters nothing anyone has reviewed, and a branch already contained in its parent moves forward without a merge commit, as rebase already does.

No flow-down is needed before landing: the merge queue tests the merge of a pull request's head with its base's current tip, which is the commit that lands.

### Hotfixes

A hotfix is a change on `stable` that flows down like any other `stable` commit.

`release/*` branches, and the backports onto them, are left out of this plan.

Squash and rebase merges are turned off everywhere.

## The Review Check

The server posts a commit status, say `cabaret/review`, on each pull request's head. It passes when Cabaret would let the change land: every owner has reviewed and endorsed, and every blocking obligation, read from the head's tree, is met. The server recomputes it whenever it writes a log, and whenever polling shows a push or a review on GitHub.

- **Merge queue.** `qa` and `alpha` land through GitHub's merge queue, one pull request per group. Landing through the server enqueues instead of merging, and the land is recorded when the queue's merge is imported. A queue candidate needs the check too: the server polls queue state on a short interval (seconds) and posts the verdict of the candidate's pull request on its merge group commit. A pull request dropped from the queue is a land that did not happen, and its lander sees why on home.
- **The server bypasses no branch rules.** It pushes only to integration branches, which are unprotected against pushes, and everything else it does (statuses, review requests, enqueueing) needs no bypass. Trunks change only through pull requests that passed the check, or by the deployment's owner.
- **Required approval counts** are removed along with `CODEOWNERS`, since a change reviewed wholly in Cabaret has no GitHub approvals.
- **Dismissing stale approvals** is turned off. Import reads a dismissal as withdrawing an endorsement, so with it on, a clean rebase or flow-down would cost every GitHub reviewer theirs, though Cabaret knows nothing they reviewed has changed. Cabaret tracks staleness itself, per file: a real change leaves files to review, a clean merge leaves none. An approval then stays shown on GitHub after a push, so the check's description names who still has files to review, and how many.
- **Availability.** With the server down, statuses stop updating and merges stop. The server is expected to stay up. Its only state is a clone whose logs are pushed to origin, so a lost VM is replaced by cloning again, losing at most what it had not pushed. While it is down, an admin can take the check out of the rules. Computing the check in a GitHub Action from the logs in git is a later option if outages become a problem, at the cost of the same logic running in two places.
- **Log integrity is light.** The goal is engineering safety, not audit. Anyone with push access could write a mark in another's name, as `open-questions.md` accepts. Protecting `refs/cabaret/**` so that only the server and exempt users push them is available if it proves needed; signed log commits are the option once local clients are widespread.
- **Shadow first.** Before `CODEOWNERS` is removed, the check is posted but not required, and compared against `CODEOWNERS`' verdict on every pull request. The server requests no reviewers meanwhile, so nobody is asked twice.

## GitHub and Cabaret Review

### Pull Requests Opened on GitHub

Someone who opens a pull request on GitHub never owes review of their own files, and opening it ready, or marking it ready, endorses it. Otherwise a GitHub-only author could never pass the check, since GitHub does not let authors approve their own pull requests and a commit never counts as its author's review. This revises "Owners re-review after every commit, their own included" for forge authors.

The rule keys on who really opened the pull request. One the server opened for a Cabaret change is authored by the server's account but is not a forge author's: its owners follow Cabaret's rules as before, and exporting never removes their review or endorsement.

### Approvals

An approval at a commit marks every file the approver has review of, at that commit, and endorses. This revises "A forge account only endorses", and `review.md`'s forge approval that counts however the change evolves, since obligations are now what the check enforces and a GitHub-only reviewer must be able to meet theirs. A later commit leaves them files again, as for any owner, and the server re-requests their review on GitHub. "Changes requested" withdraws the endorsement, as now.

### Reviewers

- A reviewer a human adds in GitHub's UI becomes an owner, and so reviews at once.
- The server requests on GitHub whoever Cabaret is asking now: owners while the change is up for review by owners, then everyone its obligations ask. For `1 of` a set, it requests every member and withdraws the rest once one has reviewed.
- Requests the server made never come back as ownership. GitHub records who made each request, which tells them apart.
- Staged review stays: owners first, then the obliged. Code owners being asked after the owners is acceptable.
- Someone other than the author reads every change. The minimum number of owners stays at Cabaret's default of two, and landing enforces it, as a safeguard the check counts. A pull request opened on GitHub with no reviewer has its author as sole owner, and the check says to add a reviewer. That reviewer becomes an owner, and their approval opens review to the obliged, whom the server then requests. Code owners are asked later than `CODEOWNERS` asks them, which is accepted.
- Bots and automated reviewers, such as Copilot, are ignored: requesting one makes it no owner.

### Identity

Cabaret identifies people by email, GitHub by login, and both directions need mapping: an approval by a login must satisfy an obligation naming an email, and an obligation naming an email must become a review request. Nobody should have to think about which identity they are using.

Logs keep the identities they were written with: emails from Cabaret, `github:<login>` from imports. Everything that reasons about review compares people, resolved through links between identities, so an owner added under both is one owner and `2 of` a role is two people. Resolving is a type: logs hold identities, and review is computed over people, so a comparison that skips resolving does not compile. Obligations name work emails; the translation from `CODEOWNERS` maps logins through the links.

There is no SSO on GitHub, so no list of every member's email. Links come instead from what GitHub has verified, one at a time:

- **Commits.** GitHub attaches an account to a commit only when its email is verified on that account. Importing a pull request's commits links its author.
- **Signing in with GitHub**, in the web UI or `cab`, which can read the user's own verified emails. This covers people who review but never commit.
- **No-reply addresses**, which hold the login.

Each link is recorded as forge events are: a commit written from the link alone, without parents, collected under a ref such as `refs/cabaret/identities`. Any device that finds a link writes the same commit, so links found by many devices join without conflict, and the server, which finds them continually, is not needed for them. An approval from an account with no link is not counted, and the server says so on the pull request, asking its author to sign in once.

A file in the tree, reviewed like any other, overrides the links: a personal email someone commits with, an email moved to another account.

This keeps the reason behind "imports never map a login to an email", since mapping happens when reading, and revises "There are no aliases" to "a person's identities are linked". An agent stays a separate person.

How the web UI authenticates is the host's choice and does not matter to Cabaret: Tailscale's identity, Google or GitHub sign-in with work accounts, or none on a trusted network.

## Obligations From `CODEOWNERS`

`CODEOWNERS` names only individuals, so each rule translates to `1 of` its owners, with no roles needed. A tool does this once, and the result is reviewed by the owners it affects.

The one difference in meaning: in `CODEOWNERS` the last matching rule wins, while in Cabaret every matching rule applies. The vendored tree has a broad rule and narrower rules for subdirectories, so in `CODEOWNERS` only the specialists may approve those subdirectories. Each gets an `obligations.toml` with `inherit = false` to keep that.

Follow obligations are wanted soon after the switch, alongside the web UI, though `CODEOWNERS` has nothing to translate into them; they are written fresh. Before a land the server requests followers on GitHub like anyone else, and the change does not wait for them. After a land, follow review is left on the archived change, and the web UI is where it is done. A GitHub-only follower can still approve a merged pull request, if GitHub allows reviews once merged (to be checked), and that approval imports as their marks on the archived change. Otherwise the web UI is the only place to do it, which is the case for having it soon after the switch.

Cabaret can also hold the header's policy: refusing, as a safeguard, an obligation with a single owner, and showing time waiting on home.

## Submodules

- A submodule reads as a file holding the commit it records, as in git's diffs, so reviewing a bump is reviewing that line.
- Whatever writes a workspace's files (adding, switching, rebasing, syncing, discarding) then checks its submodules out at the commits recorded. It clones none: most go unused, and each workspace has clones of its own. `git submodule update --init <path>` gets one, which Cabaret then keeps current; `cab workspace add` says how many there are to get. `update = none` in a submodule's config opts it out.
- A submodule at a commit someone moved it to is a local change, and committing records the bump. One the recorded commit has moved on from is stale, not changed, so that a commit never undoes a bump by accident. Going back to an older commit deliberately takes a `git add` of it first.
- A submodule whose clone was interrupted before its first checkout is not changed either, wherever it was left, and is checked out when the workspace's files are next written.
- Removing a workspace is refused while its submodules hold unpushed commits, since their repositories go with it.

Two changes bumping the same submodule conflict with no text to merge, so nothing in the tree marks the conflict: the rebase reports it and keeps the change's own commit, and later commands see no conflict.

Not done:

- Each workspace clones its submodules afresh. Workspaces could share one clone, which would also keep unpushed commits when a workspace goes.
- `cab sync` pushes a bump whose submodule commit was never pushed, which nobody else can then check out.
- Moving branches with plain git leaves submodules behind until Cabaret next writes the workspace's files.

## Local Clients

Not needed for the first version, but needed before local clients spread:

- **Performance.** Home took 5.8 seconds cold and 0.4 warm with 1,100 open changes. Fetching every log ref, scanning landed changes for review left (question 5), review diffs (question 26) and dead logs (question 18) all grow. The server measures each on the real data first.
- **Partial clones.** Cabaret reads blobs it assumes are local. Missing blobs must be fetched in a batch before any read that walks trees.
- **Workspaces.** A checkout per change costs minutes here (question 25). Reusing an idle workspace comes first, then copy-on-write clones.
- **Landing.** A local client cannot merge; landing from one writes a request to the log for the server to carry out.

## Steps

1. **Forge sync opt-in and concurrent import**, already written.
2. **Correctness on this repository.** An import that skips a failing pull request instead of failing the sync.
3. **Forge rules for review.** Forge authors owe no self-review, approvals mark files, human-requested reviewers become owners, server requests do not.
4. **Landing rules computed when reading**, in place of `carry_review`; the minimum number of owners enforced at land; `alpha` and `qa` as permanent changes, which a forge merge or close no longer archives (`bugs.md`); and the baseline of long-lived branches.
5. **Identity.** Review computed over people, and links between identities recorded from commits, sign-ins and no-reply addresses.
6. **Obligations** translated from `CODEOWNERS`.
7. **The server, import only**, then posting the check in shadow beside `CODEOWNERS`.
8. **Export, review requests and landing through the server**, the merge queue included.
9. **Switch.** The check required; `CODEOWNERS`, approval counts, dismissal of stale approvals, the workaround Actions and integration branches' pull-request requirement removed.
10. **Rebases on request** through the server, from a comment and later the web UI, with conflicts left on the rebased branch for whoever asked to fix.
11. **The web UI**, and follow obligations with it.
12. **Local clients for more people.**

## Open Questions

- **Server operations.** Who deploys it, and how it is updated as Cabaret changes.
