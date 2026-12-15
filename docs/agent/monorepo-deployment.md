# Monorepo Deployment

What it takes for Cabaret's first real deployment: one company monorepo, where some engineers move to Cabaret and the rest stay on GitHub. `open-questions.md` names this audience as the one Cabaret must work for end to end next. This doc describes how the repository works today, the shape of the deployment, the obstacles, and the order of work. Where the deployment needs a decision in `open-questions.md` revisited, it says so.

## The Repository Today

Scale:

- About 100k commits, 9k branches and 1,100 open pull requests.
- Submodules, including vendored third-party trees.
- Partial clones (`--filter=blob:none`) with several worktrees per clone are common.

Branches form a chain of trunks, one per stage of testing: `stable`, under it `alpha`, under that `qa`, and under `qa` integration branches. Work is promoted up the chain by pull request. GitHub rules forbid direct commits to every one of them, forbid force pushes, and require `CODEOWNERS` approval.

The code is critical enough that `CODEOWNERS` is worth having, but it cannot tell what has already been reviewed. It asks again at every pull request, including a promotion that only carries work already reviewed below, and a merge that applied cleanly. So the workflow is bent around it:

- Integration branches serve as pseudo-trunks. Code owner review happens when work merges into one, and is skipped when the integration branch merges into `qa`, and when `qa` merges into `alpha`.
- Moving fixes down from a higher trunk to a lower one is a GitHub Action. When the move conflicts, it opens a synthetic pull request that needs code owner review of the whole move, not just the resolution.
- Keeping work up to date with its trunk is hard, because nothing a person can push to is allowed to move freely.

All of this stands in for tracking review: reviewing work once and carrying that review as the work moves. Carrying review is what Cabaret does.

## Shape of the Deployment

- **A Cabaret server** on persistent infrastructure holds a full clone and a token whose account may bypass the branch rules. It is the only device that talks to GitHub: it syncs logs with pull requests in both directions, continually, with `cabaret.forge.sync = import-export` (`forge-sync-opt-in`). Laptops sync with origin alone. It also serves a web UI, which does not exist yet.
- **A review check replaces `CODEOWNERS`.** The server posts a required status on every pull request saying whether Cabaret considers its review complete. `CODEOWNERS` is removed, and its rules move to `.cabaret/` obligations. The other rules stay: pull requests are still required, and force pushes are still refused. A required count of approving reviews goes too, since a change reviewed wholly in Cabaret has no GitHub approvals.
- **Either side alone works.** Someone who only uses GitHub approves pull requests and is requested as a reviewer as today, and their approvals satisfy what Cabaret asks of them. Someone who only uses Cabaret never opens GitHub. Nobody needs the other side to unblock anyone.
- **Cabaret is how the awkward rules are got around safely.** Promotions, moving fixes down, and keeping changes up to date go through the server's account, and Cabaret's review state is what makes that safe.
- **The web UI comes first; local clients come slowly.** At first nearly everyone keeps using git as they do now, committing to branches and opening pull requests, and does Cabaret's log actions (marking, endorsing, owners, landing) on the server's web page. A few people, starting with the deployment's owner, use the CLI and VS Code client and are exempted from the branch rules. Rules are relaxed and local clients rolled out once the review check has earned trust.

## Challenges

### The Review Check

The server posts a commit status, say `cabaret/review`, on each pull request's head. It passes when Cabaret would let the change land: every owner has reviewed and endorsed, and every blocking obligation is met, read from the head's tree. It must be recomputed when the log moves as well as when the branch does, since review completes without a push.

The check fails closed. With the server down, nothing merges except through a bypass, which is the right default and needs an owner on call.

The bigger issue: today GitHub authenticates every approval, and with the check as the gate, the log becomes the gate. Anyone with push access can write a log commit marking files as reviewed in someone else's name. `open-questions.md` decided this was acceptable because blocking obligations are advisory and users are not malicious. Replacing `CODEOWNERS` is exactly the case where that decision does not hold, since the reason to keep the rules is that some people will not wait for review. Options:

- **The server is the only writer of log refs.** A ruleset protects `refs/cabaret/**`, and laptops send actions to the server. Simple and strong, but laptops then need the server to act, and offline work queues.
- **Signed log commits.** The server counts only marks and endorsements whose commit is signed by a key belonging to the identity named. GitHub publishes each account's SSH signing keys, so the server can check them without a key registry of its own. Laptops stay peers of each other.
- **Accept it**, and audit afterwards.

Leaning: protect log refs at first. With the web UI as the client, the server writes nearly every log commit already, and the few local-client users can be allowed to push logs as they are allowed past the branch rules. Move to signed log commits as local clients roll out, since that keeps the design local-first.

### Trunks and Promotion

`stable`, `alpha` and `qa` become permanent changes, each the parent of the next (`cab change make-permanent`). A promotion, such as `qa` into `alpha`, is a land of a permanent change into its parent. Today a promotion either asks for review it does not need or skips review it does need. With review carried, the check passes exactly when everything the promotion brings was reviewed on the way into the lower trunk.

This depends on review carried across a land (`carry_review`, question 5) working for permanent changes:

- Landing a change into `qa` carries its review into `qa`, so `qa`'s own review state says who has reviewed what it holds.
- Landing `qa` into `alpha` leaves `qa` open, since it is permanent, and the promotion's check reads `qa`'s review state.
- Question 5's gaps matter here: review is carried only for whoever reviews both, and a land performed by the forge records nothing yet. Both need closing before promotions can pass the check honestly.

Integration branches stop being needed to carry review. They can remain as permanent changes if they also serve testing.

### Moving Fixes Down

When a higher trunk moves, the server merges it into the trunk below, and so on down the chain and into open changes, pushing with its bypass. A clean merge alters nothing anyone has reviewed, so it needs no review. That replaces the GitHub Action.

A conflicted merge cannot be pushed straight into a trunk. The server instead creates a change off the lower trunk holding the merge, with its conflicts committed as text (`conflicts.md`). The people obliged on the conflicted files resolve it and review only the resolution, and it lands like any change. That replaces the synthetic pull request. Merging into open changes too is the same, with conflicts going to the change's owners. But a push to someone's pull request branch that they did not make leaves their local branch behind, which surprises people who use git alone. So the server merges into an open change only when one of its owners uses Cabaret, or asks for it from the web UI.

### Approval From GitHub

`open-questions.md` decided that a forge account only endorses and is never asked to review files. That has to change here, because obligations are what the check enforces, and someone who only uses GitHub must be able to meet theirs.

- An approval at a commit marks every file the approver has review of, at that commit, and endorses. GitHub records the commit each review was made at.
- A later commit leaves them files to review again, as it does any owner. The server re-requests their review on GitHub, which is how they find out.
- "Changes requested" withdraws the endorsement, as it does now.

This requires knowing which obligations a GitHub account satisfies, which is the identity problem.

### Requesting Reviewers on GitHub

The server requests on GitHub whoever Cabaret is asking now: owners while the change is up for review by owners, then everyone its obligations ask. For a role like `1 of storage`, it requests every member and removes the requests once one has reviewed, as home does. A change not up for review requests nobody. Cabaret users are requested too, so the pull request shows the truth to people on GitHub.

Import currently makes every requested reviewer an owner. Requests the server made must not come back as ownership. They need recording, as `open-questions.md` already plans for exported descriptions.

### Identity

Cabaret identifies people by email, and GitHub by login. Both directions need mapping: an approval by a login must satisfy an obligation that names an email, and an obligation naming an email must become a GitHub review request. It has to be seamless; nobody should think about which identity they are using.

`open-questions.md` decided there are no aliases, and that imports never map a login to an email. The second was because devices would write different commits. Mapping when reading, not when writing, avoids that. Options:

1. **GitHub login as the primary identity for this deployment.** Laptops write `github:<login>`, learned once from the token, and obligations and roles name logins. Nothing to map, but it ties identity to one forge, and agents need GitHub accounts.
2. **One in-tree file of people**, each with their emails and logins, resolved when reading. Logs stay as written, so devices still write identical commits. The server seeds it from GitHub's own linking of commit emails to accounts, and proposes additions as changes when it sees new people. Obligations can name either form.

Leaning: 2. It keeps Cabaret forge-neutral, and the server seeding it makes it automatic for nearly everyone. Signing in to the web UI through GitHub gives the server a login together with its verified emails, which links both for anyone who has used the web UI. An agent is still a separate person, with no entry of its own. This revises "There are no aliases" to "a person's identities are declared in the tree". If seeding misses too many people, fall back to 1.

GitHub teams are the other half: `CODEOWNERS` names teams, and roles are files in the tree. Either translate teams into roles once and keep them in the tree, or let a role name a GitHub team that the server expands. Leaning: translate once, so membership changes are reviewed like everything else.

### Merge Queue

At least one trunk lands through GitHub's merge queue. Landing through the forge (question 14) takes a queue as a refusal today. Instead:

- **Landing enqueues.** Where the parent has a queue, the server adds the pull request to it in place of merging. The land is recorded when the queue's merge is imported, as for any land through the forge. The change shows as queued in the meantime.
- **The check on queue commits.** A queue tests a merge group commit and requires the same checks on it. Review does not change in the queue, so the server posts `cabaret/review` on each merge group commit with the verdict of the pull requests in it. Otherwise every queued land waits for ever.
- **Leaving the queue.** A pull request removed from the queue, by a failed check or by hand, is a land that did not happen. The lander sees why on home. A push to a queued change removes it from the queue on GitHub's side already.
- **Batches.** A queue may merge several pull requests together. Each still needs its own land recorded, with the merge commit that took it in.

### Laptops Do Not Talk to GitHub

- **Sync** is with origin alone; only the server imports and exports.
- **Landing** cannot merge from a laptop: it has no bypass, and perhaps no token. Landing from the web UI is the server merging, once Cabaret allows it. Landing from a local client writes a request to the log for the server to carry out. Someone on GitHub merges with the button, since the check passes. `land_through_forge` from a laptop goes away.
- **Approving outwards** is unnecessary: an endorsement made in Cabaret counts through the check, so GitHub's approval count does not matter. "Outbound approval" in `forge-sync.md` can be dropped for this deployment.
- **Pull requests the server opens** are authored by its account. The body names the change's owners. A GitHub App instead of a user account would give better rate limits and a clearer identity for branch rules to trust.

### Performance on Laptops

It has to feel instant on every laptop, with thousands of branches and changes. Measured so far: home took 5.8 seconds cold and 0.4 warm on a nearly empty page with 1,100 open changes. Known costs that grow:

- **Fetching** every log ref on each sync, on top of 9k branches. Not yet measured.
- **Review left on landed changes**, found by scanning every landed change (question 5). This grows with history.
- **Review diffs**, which need a merge per reviewer and revision pair (question 26). Not yet measured.
- **Dead logs** that are never cleaned up (question 18). Every imported pull request adds one.
- **Permanent trunks** carry review for everything that lands in them, so their review state is large.

Most laptops at first run no Cabaret at all, so this matters most for the server and for the few local clients, and becomes urgent as local clients roll out. Laptops keep computing locally, cached by ref (`performance.md`), so the CLI and editor work offline. The server computes the same thing for the web UI and the check. Publishing the server's results for laptops to read is the fallback if local computation cannot be made fast enough. Everything above is to be measured on the real repository before optimising.

Correctness on this repository also needs:

- **Partial clones.** Cabaret reads blobs it assumes are local. gix does not fetch missing objects on demand, so they must be fetched in a batch before any read that walks trees.
- **Parent branches.** Sync does not create a local branch for a change's parent, so a change based on a trunk the user has not checked out is broken on arrival.

### Submodules

Today home and diff read a gitlink, a submodule's entry in the tree, as if it were an object of this repository, and fail. A workspace with a modified submodule is refused (`workspace.rs`). The minimum is to treat a gitlink as an opaque file whose content is its commit id everywhere a tree is walked. Supporting submodules well also needs:

- **Reviewing a bump.** The diff of a gitlink is two commit ids, which says nothing. A reviewer needs the commits and diff between them in the submodule's repository, which the server must fetch.
- **Obligations on a submodule's path** apply to its bumps, so whoever owns vendored code reviews what changes in it.
- **Conflicts.** Two changes that bump the same submodule conflict with no text to merge. The resolution picks a commit, ideally one that contains both, and committing the conflict as text (`conflicts.md`) cannot represent it.
- **Workspaces** that check out submodules at the commit the change names, and that allow committing a bump.
- **Moving fixes down** through trunks that bump submodules differently.

Whether a submodule's own repository is ever reviewed with Cabaret is out of scope.

### Workspaces

A workspace per change multiplies checkout size, dependency installs and build caches (question 25). On this repository a fresh checkout takes minutes. Options, cheapest first: reuse an idle workspace by switching it to the new change; clone an existing one copy-on-write, build caches included; sparse checkouts. Leaning: reuse first. Review and log-only actions need no workspace, so a reviewer pays none of this.

Existing worktrees are close to what workspaces are. Adopting them as workspaces saves people a second set.

### Moving Off `CODEOWNERS`

A tool translates `CODEOWNERS` into `.cabaret/` obligations and roles once. The two differ in meaning: in `CODEOWNERS` the last matching line wins, while in Cabaret every matching rule applies, from the file's directory and every one above. The translation must produce `inherit = false` and narrower patterns where needed, and is reviewed by the code owners it affects.

Obligations replace `CODEOWNERS` outright; the two are not kept side by side. The only overlap is a short shadow period before the switch, when the check is posted but not required, and compared against `CODEOWNERS`' verdict on every pull request. Any disagreement is either a translation bug or a case Cabaret meant to change, such as a promotion.

### Writing Where Everyone Sees

Export, review requests and the check all write to pull requests that people who do not use Cabaret will see. Each is tried first on a sandbox repository with the same rules, then turned on for the real repository.

### Initial Import

Importing every open pull request took 15 minutes serially and 74 seconds fetching 16 at a time (`forge-import-concurrent`). Later syncs take a few seconds. Left open: paging is untested, and one failing pull request, or a rate limit, fails the whole sync. The server should skip a failed pull request and retry it next sync.

## Steps

In order. Each step is a change or a small stack.

1. **Forge sync opt-in and concurrent import** (`forge-sync-opt-in`, `forge-import-concurrent`).
2. **Correctness on the repository.** Gitlinks read as opaque, local branches for parents, and an import that survives a failed pull request.
3. **The server, import only.** Full clone, on an interval, writing nothing to GitHub. Measure its costs on the real data.
4. **The web UI**, signed in through GitHub: home, review diffs, marking, endorsing and owners, with the server writing the log.
5. **Identity.** The people file, seeded from GitHub and from web UI sign-ins, read wherever identities are compared.
6. **Approval from GitHub marks files**, and review requests go out from the server.
7. **Obligations translated from `CODEOWNERS`**, and roles from teams.
8. **The review check, in shadow**, compared against `CODEOWNERS`.
9. **Protected log refs**, writable by the server and the few exempted local-client users.
10. **Export and landing through the server.** Land requests carried out by the server, enqueuing where a trunk has a merge queue.
11. **Required check, `CODEOWNERS` removed.**
12. **Trunks as permanent changes.** Review carried through promotions, and fixes moved down by the server with conflicts as changes. This is where the integration-branch workflow can retire.
13. **Submodules supported well**: bump review, gitlink conflicts, workspaces with submodules.
14. **Local clients for more people.** Signed log commits in place of protected refs, laptop performance from what step 3 measured, partial clones by batch fetch, reusable workspaces.

## Open Questions

- Who owns the server, where its token comes from, and who is on call when the check fails closed.
- Whether a land request is a new log action, and how a lander learns that the server refused it.
- How a user notices the server has stopped importing, since their home would only go stale. Home says when the device last synced, not when the server last imported.
- Whether the check should pass for a promotion whose carried review is incomplete only because of question 5's gaps, or hold it until they are closed.
- Whether people keep integration branches for testing once review no longer needs them.
