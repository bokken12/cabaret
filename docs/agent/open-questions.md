# Open Questions

Design decisions Cabaret has made but not yet written into `docs/`, and those it has not yet made. An open entry says what is in tension, the options seen, and a lean where there is one. When a question is settled, move it to Decided with the reasoning, and remove it from the open ones. Open questions keep their numbers, so the numbers have gaps.

Questions already tracked elsewhere are not repeated: forge sync's are in `forge-sync.md`, the log format's in `log-evolution.md`.

## Decided

### The first audience is a monorepo organisation

Of one person with agents, a partly adopted GitHub team, and a monorepo organisation, the last is the one Cabaret must work end to end for next. So obligations, roles, and cost at scale are the product, and questions below are weighed for that audience first. Obligations files and roles are wanted early, not after the forge work.

### Every owner reviews every file

Landing asks each owner to have reviewed every file at its current revision and to have endorsed, the author included. This is what the code does. Coverage by any one other reader, and endorsement alone, were both turned down.

The exception is a change's forge author, who owes no review of what they opened (below).

### Landing always writes a merge commit

A land never fast-forwards, into the trunk or into any other parent. The merge commit's message carries the change's title and description. `git log --first-parent` is then the list of changes for anyone without Cabaret, bisecting by first parent tests one change at a time, and a landed change has one hash to name and revert.

A stack landed together lands children into their parents first, so that it reaches the trunk, and any merge queue there, as few times as it can: once where it has one lowest change. The trunk's first parents then list the stack and not each change of it, whose merges are along the second parent. Landing the lowest change first would list each, and was turned down for having to wait on a queue between them.

The commit's message is the title, then the description, then a `Change: <id>` trailer. The change's log records the commit as its land.

### Blocking obligations are advisory

Cabaret does not enforce review against someone set on evading it, for a monorepo organisation as for anyone. `assumptions.md` stands: users are not malicious, and protection belongs to another layer. A blocking obligation differs from a follow one in what landing refuses by default and what the next step asks for, and a safeguard can be allowed past. A required CI check and a landing service were turned down.

This means a mark naming its reviewer inside the action is acceptable, and log commits need no signatures.

### Forge accounts stay separate and on the sidelines

A forge account is its own identity and is not mapped to an email, by the forge's public email or by a file in the tree. It owns what it opened or a person requested it on, and by approving it reviews every file as they then were and endorses. Whether a change may land is computed from the log alone and is the same on every device.

### There are no aliases

An identity is one email or one forge account, and nothing declares that another identity counts as you. The two uses aliases had are met otherwise:

- **An agent** is a separate person. It adds its human as an owner when a change is ready for them, as a direct report would, and that is what puts the change on their home. A person has no oversight of their agent that they would not have of a colleague.
- **A forge account.** Someone who opened a pull request on the forge and wants to operate the change from Cabaret adds their email as a second owner. People are expected to work mostly on one side, so nothing more is planned for those on both.

### Approvals come in from the forge and are not synced out

An approval on the forge is imported as an endorsement. Nothing keeps the forge level with endorsements made in Cabaret. The one outward act: endorsing a change that has a forge change also approves it there, at that moment, when the endorser's device is authenticated to the forge. It is part of the action, tried once, and not retried or reconciled.

### Roles are files in the tree

A role is defined in a file under a directory such as `.cabaret/`, naming its members. Membership changes by landing a change that edits the file, so it is versioned and reviewed like everything else. A repository-level store outside the tree was the alternative.

### A creator endorses explicitly, and that opens review

Creating a change does not endorse it. Its owner writes it, reviews their own files, and then endorses, which says it is ready for others; endorsing is what puts the change up for review. Nobody but its owners is asked to look before then: at `reviewing: none` a change stays in every owner's inbox, its next step to request review.

A draft on the forge is the same state: importing one does not endorse it, and its author's endorsement comes when it is marked ready.

### Owners review before anyone obliged

Review runs in two stages. First every owner reviews and endorses. Only then are those the obligations files name asked. An agent's change therefore goes: the agent reviews its own work and adds the relevant person as an owner; that person reviews; then file reviewers see it.

`Reviewing` records the stage and advances on its own: to `owners` at the first endorsement, and to `all` once every owner has reviewed and endorsed. It never moves back on its own. A later commit gives owners files to review again but leaves the change with everyone, since commits, a reviewer's `CR` among them, are part of reviewing and should not pull a change out from under those midway through it. An owner narrows it by hand when, say, a rewrite makes further file review a waste.

A change needs one owner, and `minimum-owners` in `.cabaret/config.toml` asks for more, as a repository does that wants someone other than a change's creator to review it before the second stage. The move to `all` happens on its own only once there are that many; owners who are too few and have reviewed and endorsed are told to add owners as the next step. Setting `all` by hand with too few is a safeguard like any other, and can be allowed past.

### A forge account reviews by approving

An identity known only as a forge account reviews as anyone does, by the one means its forge gives it: an approval reviews every file as the commit it was made at had them, and endorses. A later commit leaves it files again. Whoever opened a pull request owes no review of it, since a forge lets nobody approve their own. So someone who has never used Cabaret meets what a change asks of them through the forge's own flow. This replaces "a forge account only endorses", which let a change pass review that a forge account had approved many commits ago.

### Roles are read with the obligations that ask for them

The base's obligations ask for roles as the base has them, and the tip's as the tip does, and the same rule holds: whoever's review an edit to a role alters must review that edit.

### Endorsement is permanent

An endorsement holds however the change evolves. It vouches for the change's intent; reviewing every file at its current revision is what catches later commits, and every owner must do that too. A forge approval, which can say nothing finer, means the same thing.

### A change's id is generated, and its log stays put while it is in use

A change keeps its id and its log at `refs/cabaret/changes/<id>` after it is archived, since review of a landed change is common and is written to that log like any other. Two changes with one id would have their logs merged, and devices can create changes without having synced, so ids are generated, like `walnut-ember-7k3qx9fm`, with 65 bits of entropy:

- What a person enters is the title, which may repeat and change. Frontends call a change by it, and ids are for machines and the CLI. So it is to be short: one over 60 characters is refused by a safeguard, though one from a forge is taken as it is.
- The id carries nothing of the title, which it would contradict after a retitle. Its two words are to recognise it by, and its digits make it unique.
- It is also the branch's name, so `cabaret.prefix` (`cab config prefix set joel/`) can go before it, for those who like their name on their branches. It adds nothing to uniqueness, which the generated part has alone.
- For the same reason one can be given instead, for trunks and where a forge's rules look at branch names. One under 10 characters is refused by a safeguard: a low bar that catches the likes of `fix-typo` without judging the rest.

### Logs of quiet changes move to one archive ref

Refs should not accumulate for ever: every fetch lists them all. Archiving moves nothing, as review of a landed change is common. A repository can have the log of an archived change move into `refs/cabaret/archive`, and its branch deleted, once the change is quiet. By default both stay, as deleting is for a repository to ask for.

- Quiet is archived for `delete-archived-after-days` in `.cabaret/config.toml` (a number, or `"never"`, the default) with nothing happening: nothing written to the log, the branch just where archiving left it, and nothing imported from its pull requests. No open change may be on it.
- Each change goes by the config at its own tip, so a new setting applies to the changes that have it, not to those archived before. One whose config cannot be read is kept.
- A branch that has moved at all is kept, even one moved to what its parent holds, as someone is using it. So is one whose log does not say where archiving left it.
- What happens on a pull request counts by being imported, so only the import reads the forge. A comment on a closed one is an event without actions, and a closing says where it left the branch, which GitHub keeps however much is pushed since.
- The archive's commit has each branch it deletes as a parent beside the log, and its message names both, so `git log refs/cabaret/archive` is enough to bring either back.
- One ref for all, whose commits take each log's head as a parent and whose tree finds that head by change id. One ref per period would need a search across them.
- Whichever device syncs does it, so there is no role to configure. One atomic push updates the archive and deletes the refs, each only if origin still has it as last seen, so the loser of a race changes nothing.
- Only origin's archive counts. A device never writes its own ahead of the push, so there are never two to merge.
- Sync drops a log the archive holds all of before it pushes, so a stale device does not put it back. A Cabaret from before the archive does, and the next sync of a newer one takes it out again.
- A write after the move, such as a late review, gives the log its ref back, continuing from the archived head, until it is quiet again.
- A name whose log is archived is refused for a new change. One made with git or on the forge can still meet an old log, and then reads as that change, archived, with commits pushed past it.
- Home and the list of changes leave archived logs out. The change still opens by its id, and is still listed where it landed.

### The trunk is a parent everyone has reviewed

Landing into the trunk follows the same rules as landing into any parent, with the trunk standing as fully reviewed by everyone. Of `review.md`'s cases only the two with a reviewed parent can then arise: a reviewer who had finished the child has nothing left, and one who had not keeps that review on the child, archived, to get to afterwards. Review state is never carried into the trunk.

### The forge lands when there is one

Where origin is on a forge, landing asks the forge to merge, since a protected trunk refuses a local merge pushed to it. The forge is asked for a merge commit; where the repository allows only something else, that is used. With no forge, landing merges locally. A change is then archived by importing the forge's merge, so the log never says landed before origin's branch does.

### Squashing is supported and discouraged

A repository that only allows squashing can still land through Cabaret. It is a degraded configuration: a squash throws away the history a change shares with its children, so each must merge with the same work under another commit. Cabaret says so each time it squashes.

### Sync assumes a divergence is honest

When origin and the local branch have each gained commits, sync merges them, and a conflict leaves the change conflicted like any other merge. Cabaret does not try to tell this from a history that was rewritten, which it cannot do reliably: a rewrite done locally, or one another tool fetched first, looks the same. Whoever rewrites history with git works around Cabaret while doing it, by turning background sync off (`cab config sync-interval set 0`) and syncing by hand when the branch is as they want it. No record of what was last synced is kept for the purpose.

### Obligations are read from the base and the tip, and their edits are reviewed by those they affect

Each file a change edits, adds, deletes or moves answers to the obligations of its base and of its tip, each under its own roles, as in Iron. A moved file answers at both of its paths. So a change cannot make its own review easier by dropping a rule, joining a role or moving a file out from under one. Whoever a change alters the obligations of must besides review that alteration, so nobody is taken off review without seeing it, even by a change to no file they review.

### A change can be reverted by building its inverse

A command takes a landed change, archived or not, and creates the change that undoes it. That change is reviewed like any other, so whoever was obliged to review the original's files is obliged again.

### Obligations are independent of `CODEOWNERS`

Cabaret neither reads nor writes `CODEOWNERS`, which is one flat file with no roles and no hierarchy. A reviewer the forge requests, by `CODEOWNERS` or by hand, becomes an owner as a forge account. Obligations may name forge accounts, as anything that names a person may, but the two systems do not feed each other.

### Committing is deliberate, and everything committed is pushed

A commit is the act of saying a piece of work is whole. `publish.md`'s alternatives, automatic commits with a lock and a local shadow history, are not pursued. Sync pushes a change's commits whatever its `reviewing`, since one person works across several machines. What `reviewing: none` withholds is attention: the change is on its owners' homes and no one else's. A setting to keep unreviewed changes off origin is conceivable for someone on one machine, and is not planned.

### A change with several parents has no forge change

It gets a pull request once its parents have coalesced into one, and not before. A pull request into a synthetic merge of the parents is possible, and would be a great deal to keep level.

### Reviewers have push access

Review state and comments are written to origin, so reviewing needs push access, and pull requests from forks are not imported. Cabaret is for teams who share write access to one repository. A log namespace per identity, which a fork could carry, is not pursued.

### Owners re-review after every commit, their own included

A commit never counts as its author's review of it: reviewing your own work is a separate step from writing it. After any commit each owner has files to review again. An owner who is not around, such as an agent whose session ended, is handled by the safeguards that already allow landing past outstanding review, or by handing the work back: a person who edits an agent's change should have an agent review those edits, even one without the original session.

### Commits pushed past a land wait for the change to be unarchived

Commits can reach a change after it landed, most often from a device that had not yet heard of the land.

- An archived change stays archived whatever its branch gains, so that it is open or not by what its log says alone, as a forge's pull request is.
- One whose branch holds commits that neither what was archived nor its parents have asks its owners to unarchive it. Nothing records this: it is read from the branch. Unarchiving takes the commits up, for review and landing of those alone.
- Only owners are asked, so the work is hidden from everyone else until one of them acts. The alternative, reading such a change as open, shows it to its reviewers at once, but leaves a change open whose pull request is closed, with no write to say it should be reopened.
- Those commits are synced like any others, and keep the change's log and branch from being cleared away.
- A branch moved to somewhere within its parent, as git may leave one after a merge, asks nothing.
- Committing with `cab` to an archived change is refused.
- An earlier forge change that was merged cannot be reopened, so export opens a new one from the same branch, and the change's forge state is that of its latest forge change.

### Sync moves only clean workspaces

A workspace with uncommitted changes is left alone, and its branch with it, so files never change under a running agent or an open editor. The change shows as behind origin, and the merge with origin happens at the next commit or an explicit sync. Because starting work far behind origin stores up merging, being behind is nudged: syncing is offered as the next step.

### Review is the conversation

A reviewer comments by committing a `CR` into the change. That commit gives every owner the file to review again, which is how the comment is seen. The author answers beneath it or acts on it and commits, which gives the reviewer review in turn. Lines that only add or remove a `CR` are reviewed like any others. The same back and forth is expected in the description.

### Forge comments are imported, as comments on the change

A comment made on the forge reaches Cabaret as a comment in the log and is shown with the change, beneath its description. It is never shown inline in a diff: a comment the forge attached to a line carries a snippet of that line, or a link to it, and is otherwise a comment on the change like the rest. Nothing is sent the other way.

### Converting to draft withdraws the author's endorsement

A pull request converted back to draft imports as its author unendorsing and `reviewing` returning to `none`, the reverse of marking it ready.

### Children of a squashed change rebase like any other

No repair is attempted. Each child merges with the parent that now holds the squash, and conflicts are resolved by hand. Being made to squash may itself be a safeguard, so that it is never done without being told what it costs.

### The obligations and roles files

Both live in a `.cabaret/` directory, and obligations are TOML. Should that prove too hidden, a visible file beside the code is the alternative.

Each role is a file of its own at the root, `.cabaret/roles/<name>`, holding one member per line, each an email, a forge account such as `github:alice`, or another role. A name with neither an `@` nor `github:` is a role, and a role that reaches itself is an error.

```
alice@example.com
bob@example.com
infra
```

One file per role, rather than one file of all roles, lets an obligations rule govern a single role's membership, keeps every member on a line of their own so that concurrent edits merge, and makes the roles a change touches the files it changed.

Obligations are a file `.cabaret/obligations.toml` in any directory, governing that directory and all below it.

```toml
inherit = false

[[rule]]
files = ["**/*.sql", "schema/**"]
block = "1 of storage | 3 of infra"
follow = "dave@example.com"
```

- A rule applies to the files its patterns match, relative to the directory holding the file.
- `block` must be satisfied before a land. `follow` asks for review without holding the land, and stays due after it.
- An expression names people and roles. `2 of storage` is two members and a bare name is one; `|` is or, `&` is and.
- A person does their part by marking the file reviewed at its current revision, as an owner does. An owner who is a member counts.
- A file must satisfy every rule that matches it, from its own directory's file and each one above. `inherit = false` leaves out those above.
- While `1 of storage` is unmet the change is on every member's home, and leaves the others' once one has reviewed.
- A rule that waits for time to pass is left out for now.
- The minimum number of owners is set once for the repository. A change has as many as its own config asks for or any parent's, whichever is more, so it can raise the number it lands under and not lower it.

### Repository-wide settings live in a root config file

What every device must agree on is a file in the tree at the root, such as `.cabaret/config.toml`. The minimum number of owners is one such setting.

### Merge drivers are git's to configure

`.gitattributes` names the driver for each file, and each user's git config says how to run it, as for any git merge. Rebases and the bases reviews are against use the same drivers. The rest of a user's git config has no say: conflicted merges are committed, so two people who meet the same conflict should write the same tree (`conflicts.md`).

- Someone without the driver merges by lines, as git has it, and so has more left to review, never a failure.
- A driver named in Cabaret's own config with an exact version was built and turned down. Four releases of mergiraf merged 200 files from real merges identically, and everyone would have had to install it.
- The command cannot come from the tree: Cabaret merges to show a page, so it would run whatever a pull request's author wrote.

### A description merges among Cabaret's writers and is set whole on the forge

A description is a place to converse and edit together, like the code, so two people editing at once both keep their words. A forge's pull request body is one value set whole. Where the two pull against each other, Cabaret's users are favoured.

- Among Cabaret's writers a description is merged three ways, with conflicts kept as text. It is held as a file in the log commit, not as the commit's message.
- Export sets the pull request's body to the description whenever they differ, conflict text included.
- An edit made on the forge imports as an event that replaces the description. By the fold's rule for forge events it beats a Cabaret edit that had not seen it. That is the one case where words drop out, and they remain in the log's history.
- An event setting the description to a text the log has held before changes nothing. It is the forge saying back what was exported to it, which arrives a sync later and must not undo an edit made meanwhile.

Merging a forge edit three ways, against the body last exported, would lose nothing. It needs a record of what was exported, and is left for later.

### Review of an altered obligation is at the level of the obligation

What an altered rule asks for, before and after, is asked of the file that alters it: a rule that blocks on one of a role is removed by review from one of them, and one that asks to follow holds nothing up. Whoever could have let any edit through can so let the rule go, and someone who has left holds up nothing. Everyone else a rule starts or stops naming follows the alteration, so nobody is taken off review without being shown it. Waiting on each person named was the alternative, and asked all of a large role to approve what any one of them could.

### Landing weighs every obligation, whatever the stage

`Reviewing` says who is being asked now. Landing asks a different question, whether everyone who must review has, and so is refused while a blocking obligation is unmet even on a change still up for review by its owners alone.

### Only owners and the obliged have review

Anyone can read a change's diff. Only its owners and those its obligations ask have files to review and can mark them.

### An obligations or role file is reviewed by those above it, by itself, and by those it alters

Such a file is a file like any other: the obligations files above it govern it, and so does it itself, since a rule for everything in a directory should not except the file that holds the rule. Besides that, whoever a change to it alters the obligations of reviews it. Being reviewed only as an ordinary file was turned down. The alteration is shown as review of the obligations or role file; Iron instead shows each file whose obligations changed as having a diff in its metadata, which remains an option.

### A broken obligations or role file is a state of the change

A change whose tip holds an obligations or role file that cannot be read, or a rule naming a role that does not exist, is broken in the way a conflicted change is. It is shown red on home, its owners' next step is to fix the file, it is not shown to those who do not own it, and landing it is refused by a safeguard. Nothing else fails on its account.

### A join stays on what one parent landed into until the others catch up

A change on `left` and `right` is on `main` and `right` once `left` has landed, though `right` is on `main` itself. Listing `right` alone would measure the change against a parent without the work of `left`, and ask for its review again. Fixing the parents drops `main` once `right` has taken the land in.

### A land is recorded in the log

Landing writes to the change's log the tip it landed at and the bases it then had. A landed change's diff is otherwise empty, its parent having taken everything in, so this is what lets review left on it be shown and done afterwards, follow review above all. It also gives the change's landed hash, and gives a revert something exact to undo. A land performed by the forge records the same when its merge is imported.

### Review opens to all only as an endorsement is made

The move to `all` is weighed when an owner endorses, and at no other moment: a mark never widens review. Endorsement being permanent, a change an owner has narrowed stays narrowed while its owners review it again, until someone widens it by hand, which is one command or key. It opens by itself again only on a truly new endorsement, such as that of an owner added since.

### A landed change is up for review by all

Once landed, a change is past being held back from anyone, so whoever its obligations ask has their review of it left whatever stage it landed at. This is derived from the land, and writes nothing.

### The next step is the same whoever is looking

It says whom it is for, from which each viewer's own part follows: a step for them is in their inbox, and one for others is in the outbox of the change's owners. Review names both those with files left and the owners who have none, who can endorse meanwhile. A `CR` to fix comes before review, though whoever has files left still has them in their inbox.

Catching up with parents comes once everyone has reviewed and endorsed, since parents move all the time and a clean rebase alters nothing anyone has reviewed. Broken states, obligations among them, come before all of these.

### A role edit is weighed by how the role is used

An edit to a role file alters every rule that asks for the role, so what each asks for, with the members before and after, is asked of the edit. Joining a role is thus reviewed by those already in it. The rules are found by reading the obligations files of the tree, which also finds any left asking what the role can no longer give. Role edits are rare and obligations files few, so the scan is affordable.

### What was exported to the forge is recorded

The description last sent to a forge change is kept in the log. An imported body is then Cabaret's own echo exactly when it equals that, so a body cleared or restored on the forge is taken as the edit it is. The same record is the base for merging a forge edit three ways with the description, in place of replacing it whole. This can wait behind the rest.

## What Review Means

### 5. Review left on a landed change

Review is carried across a land into a parent with parents of its own (`carry_review` in `crates/lib/src/review.rs`), and never into a root. Left open:

- Review left on a landed change is measured against what its land recorded, so it stays to be read and marked there.
- Home looks through every landed change for review left, until its log moves to origin's archive. That cost grows with how much lands in `delete-archived-after-days`, so without end by default.

### 6. Obligations that a change edits

Decided: obligations are read from the base and the tip, and whoever a change alters the obligations of reviews that alteration. Left open:

- Obligations inherit down the tree, so an edit to one file, or a new `inherit = false`, can alter obligations on files far from it. "Alters the obligations of" has to be computed over what each person was asked to review at the base against the tip, not read off the lines that changed. The same goes for an edit to a role.

### 27. Conflicts met while reviewing

Reviewing a stack whose lower changes were edited showed many conflicts in the review diffs, more than felt warranted. Not yet investigated. What is known:

- A reviewer's left side is their last reviewed revision with the bases merged in (`Change::unread_diffs`), so a conflict between that revision and a parent's new work is written into the left side as markers. The diff then reads as the removal of marker blocks, whether or not the rebase that followed met the same conflict.
- A rebase commits its conflicts, so a reviewer who marks between the rebase and its resolution reads markers on either side.
- The stack in question had its bottom change rewrite types that every change above extended, so those conflicts were real ones.

To find out:

- Whether any conflict shown was one a merge resolves by itself, which should then never reach a reader.
- Whether choices made here raise the count: the uniform diff3 style and its volume, merging each base in turn, or measuring from the last reviewed revision when the rebase's own result is at hand.
- Whether a conflict the author has already resolved should be shown to a reviewer as a conflict at all, or only as the resolved text against what they last read.

## Landing

### 13. Building a revert

Decided: a command builds the change that reverts a landed one. Left open:

- Reverting a merge in git records the merge as still applied, so landing the original branch again brings nothing back until the revert is itself reverted. Bringing a reverted change back is then "revert the revert", as a third change, and the original stays archived.
- A change that landed by squash has no merge to revert, only the squashed commit.
- Whether the revert's owners and reviewers start as the original's.

### 14. Landing through the forge

Decided: the forge performs the land whenever the change has a forge change, whatever its parent. `Cabaret::land` asks for the merge, then syncs to import it (`land_through_forge` in `crates/lib/src/sync.rs`). Left open:

- A repository that allows no merge commits refuses the merge. It is to be asked for what it does allow, and the squash said aloud.
- Review is carried into the parent by the import that first records a merge, whoever asked for the merge: landing here, a merge queue, or someone on the forge's own site. It is measured from what the merge was made onto. Recording and carrying are two writes, so a failure between them leaves the review uncarried. Two devices that import the same merge before either has the other's log each carry it, from what each then knows.
- A change whose forge change is closed or merged, then reopened here, cannot land: export has yet to open another from the same branch.
- A parent with a merge queue queues the land rather than making it (`Landing::Queued`), and a later sync imports the queue's merge as it does one made on the forge's own site. The queue's adding and dropping of the change are imported too, so its next step says it is queued, or that it was dropped and why. A change dropped reads so until it is queued again, whatever is committed to it meanwhile.
- Whether GitHub counts a pull request as updated when its queue takes or drops it, which is what has a sync read its events again, is unchecked.
- A change records what landed in it (`receive`, the landing change and the commit), written by whoever records the land: landing here, or the import that first learns of a forge's merge. Its page lists lands from that, since a forge words its merge commit itself. A trunk so gains a log entry for every land into it, and each read folds them all. Lands from before this are still told from their commit's `Change:` trailer.
- A queue refuses a pull request whose required checks have yet to pass, as does a plain merge the forge holds for them. Asking the forge to merge once they pass (GitHub's auto-merge) would answer both.
- Enqueueing has only been checked against GitHub's schema, never run against a repository with a queue.

## Changes And Their Names

### 18. Purging what a log keeps

A mark's commit takes the reviewed revision as a parent, so a log keeps every reviewed revision reachable for as long as it exists. A commit that was reviewed and then force-pushed away, say because it held a secret, survives on origin under the log. Once the log is archived, removing it takes rewriting the archive rather than deleting one ref.

## Comments

### 20. Comments in the log

Decided: a `CR` in the code is the main comment, and forge comments are imported as comments on the change. The `CR`s a change adds, but for `CR-soon` and `CR-someday`, are to be fixed before it lands: fixing them comes ahead of endorsing, and landing with any left is refused by a safeguard. Left open:

- Whether Cabaret users write log comments themselves, or say such things in the description.
- Writing a `CR` needs a workspace for a change the reviewer may only be reading.

## Committing And Syncing

### 23. What is left of rewrite handling in sync

Decided: sync assumes a divergence is honest. Left open:

- Sync recognises one rewrite, origin's tip no longer containing what was last fetched. It then follows origin when nothing local would be lost, which stays: a teammate's force push is not undone by a stale local copy. When the local branch has commits origin never had it refuses; whether that should merge instead is undecided.
- A local branch is sometimes work in hand and sometimes a copy left from earlier that its holder has forgotten, and only the first should ever send anything up. The direction agreed is that Cabaret draws no line between a branch here and on origin: a local branch is temporary, appearing when there is something origin does not have yet, as while offline, or a workspace to hold it, and going once it is level with origin, so that it is never in the way of a force push. A change with no local branch has origin's tip and is listed as any other. The first write to move that tip, or a workspace checking it out, makes the branch, and sync deletes any branch origin has all of that no workspace holds, whether or not Cabaret made it. Whoever uses git beside Cabaret sees fewer branches in `git branch`, but `git switch` makes one from origin's by name.
- A branch that stays, held by a workspace or with unpushed commits, can still be merged with what origin dropped, when another tool fetched the rewrite first. Keeping a record of the tip last level with origin would tell.

## Cost

### 25. A workspace per change

Deferred until the core is in place. Dedicated workspaces multiply checkout size, dependency installs and build caches by the number of open changes, which a large monorepo will feel. Copy-on-write clones and workspaces reused across changes are the candidates of interest; sparse checkouts are another.

### 26. Review diffs need a merge

A reviewer's left side is the merge of their last reviewed revision with the change's bases, per file revision marked. The home page needs to know, for every change and every reviewer, whether that diff is empty. `performance.md` says to cache by ref, but this result depends on a revision pair, and there is no measurement yet of what it costs on a large repository.
