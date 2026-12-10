# Open Questions

Design decisions Cabaret has not yet made, and places where its docs or code pull against each other. Each entry says what is in tension, the options seen, and a lean where there is one. When a question is settled, move it to Decided with the reasoning, and remove it from here.

Questions already tracked elsewhere are not repeated: forge sync's are in `forge-sync.md`, the log format's in `log-evolution.md`.

## Decided

### The first audience is a monorepo organisation

Of one person with agents, a partly adopted GitHub team, and a monorepo organisation, the last is the one Cabaret must work end to end for next. So obligations, roles, enforcement, shared identity, and cost at scale are the product, and questions below are weighed for that audience first.

### Every owner reviews every file

Landing asks each owner to have reviewed every file at its current revision and to have endorsed, the author included. This is what the code does. Coverage by any one other reader, and endorsement alone, were both turned down.

Still to square with this:

- `forge-sync.md` lists as its intended end state that an owner must endorse but need not review each file. That no longer holds for owners in general.
- A forge account marks no files, so an owner known only as `github:alice` cannot meet this rule. Its approval reading as a review of everything (`review.md`) is the exception that keeps such a change landable.
- An agent that owns what it wrote must review it too (question 11).

### Landing always writes a merge commit

A land never fast-forwards, into the trunk or into any other parent. The merge commit's message carries the change's title and description. `git log --first-parent` is then the list of changes for anyone without Cabaret, bisecting by first parent tests one change at a time, and a landed change has one hash to name and revert.

Not built: `Branch::merge` fast-forwards a branch with nothing of its own, which is right for a rebase and wrong for a land.

### Comments live in the code and in the log

A `TODO` in the code is for something to fix, and blocks a land. A comment in the log, anchored to a file and revision, is for discussion, and is what syncs with a forge's review comments. Question 20 keeps what this leaves open.

### Blocking obligations are advisory

Cabaret does not enforce review against someone set on evading it, for a monorepo organisation as for anyone. `assumptions.md` stands: users are not malicious, and protection belongs to another layer. A blocking obligation differs from a follow one in what landing refuses by default and what the next step asks for, and a safeguard can be allowed past. A required CI check and a landing service were turned down.

This means a mark naming its reviewer inside the action is acceptable, and log commits need no signatures.

### Forge accounts stay separate and on the sidelines

A forge account is its own identity and is not mapped to an email, by the forge's public email or by a file in the tree. It is used as little as possible: it owns what it opened or was requested on, and it endorses by approving. Whether a change may land is computed from the log alone and is the same on every device.

### There are no aliases

An identity is one email, and nothing declares that another identity counts as you. The two uses aliases had are met otherwise:

- **An agent** is a separate person. It adds its human as an owner when a change is ready for them, as a direct report would, and that is what puts the change on their home. A person has no oversight of their agent that they would not have of a colleague.
- **A forge account.** Someone who opened a pull request on the forge and wants to operate the change from Cabaret adds their email as a second owner. People are expected to work mostly on one side, so nothing more is planned for those on both.

Not built: `cabaret.alias`, its commands, and the recording of the authenticated forge account as an alias during sync are still in the code, and `identity.md` still describes them.

### Approvals come in from the forge and are not synced out

An approval on the forge is imported as an endorsement. Nothing keeps the forge level with endorsements made in Cabaret. The one outward act: endorsing a change that has a forge change also approves it there, at that moment, when the endorser's device is authenticated to the forge. It is part of the action, tried once, and not retried or reconciled.

### Roles are files in the tree

A role is defined in a file under a directory such as `.cabaret/`, naming its members. Membership changes by landing a change that edits the file, so it is versioned and reviewed like everything else. A repository-level store outside the tree was the alternative.

### A creator endorses explicitly, and that opens review

Creating a change does not endorse it. Its owner writes it, reviews their own files, and then endorses, which says it is ready for others; endorsing is what puts the change up for review. Nobody else is asked to look before then.

A draft on the forge is the same state: importing one does not endorse it, and its author's endorsement comes when it is marked ready.

### Owners review before anyone obliged

Review runs in two stages. First every owner reviews and endorses. Only then are those the obligations files name asked. An agent's change therefore goes: the agent reviews its own work and adds the relevant person as an owner; that person reviews; then file reviewers see it.

`Reviewing` records the stage and advances on its own: to `owners` at the first endorsement, and to `all` once every owner has reviewed and endorsed. It never moves back on its own. A later commit gives owners files to review again but leaves the change with everyone, since commits, a reviewer's `TODO` among them, are part of reviewing and should not pull a change out from under those midway through it. An owner narrows it by hand when, say, a rewrite makes further file review a waste.

A change is expected to have a second owner, so that someone other than its creator reviews it before the second stage. So the move to `all` happens on its own only when there are at least two owners; a lone owner who has reviewed and endorsed is told to add owners as the next step. Setting `all` by hand with one owner is a safeguard like any other, and can be allowed past, as a repository of one person will.

### A forge account only endorses

An identity known only as a forge account is never asked to review files. It owns what it opened or was requested on, and the change waits for its approval, which is its endorsement. So someone who has never used Cabaret needs no mapping and no obligations, and the forge's own flow is all they see.

### Roles are read from the tip

A change reads roles from its own tree, as it does obligations, and the same rule holds: whoever's review an edit to a role alters must review that edit.

## Who Cabaret Is For

### 2. Reviewers need push access

Review state lives in `refs/cabaret/changes/*` on origin, and reviewer comments are commits on the change's branch. Someone who cannot push to origin can neither review nor comment, and pull requests from forks are skipped on import. This rules out the usual open-source shape, where contributors and many reviewers work from forks.

- Accept it: Cabaret is for teams who share write access.
- Give each identity its own log namespace (Radicle's per-peer refs, noted in `git-merge.md`) so a fork can carry a reviewer's log.

## What Review Means

### 5. Review state after a land

Decided: the trunk is a parent everyone has reviewed. Left open:

- `review.md`'s cases for a parent with review state of its own are not built: landing leaves marks untouched, so whoever reviewed the child sees its diff again in the parent.
- Review left on a landed change is done on the archived change, so marks are still written to a log that has moved to the archive namespace (question 18), by people who must therefore still fetch it.
- Which revision a landed change's remaining review is against: the tip it landed at, with the bases it then had.

### 6. Obligations that a change edits

Decided: obligations are read from the tip, and whoever a change alters the obligations of reviews that alteration. Left open:

- Obligations inherit down the tree, so an edit to one file, or a new do-not-inherit marker, can alter obligations on files far from it. "Alters the obligations of" has to be computed over what each person was asked to review at the base against the tip, not read off the lines that changed.
- Whether that review is blocking for someone whose obligation was only to follow.
- "Three days have passed" makes readiness depend on a clock. It needs a named start (review requested, last commit), and that time has to come from the log.

### 7. Obligated reviewers and the forge

Forge sync turns requested reviewers into owners, on the grounds that there is no separate reviewer. Obligations create exactly that: someone who must review some files, does not own the change, and need not endorse. Once they exist:

- Does a requested reviewer stay an owner, or become an obligated non-owner?
- What does a GitHub approval from a non-owner mean? `review.md` says it reads as having reviewed everything, forever.
- Do obligations replace `CODEOWNERS`, generate it, or read it? A partly adopted team has one already, and GitHub enforces only that one.

### 8. The roles file

Decided: roles are files in the tree, read from the tip. Left open: the file's format and place, and whether a role can name another role. Iron's handling of obligation and role edits is the comparison to read.

## Identity And Trust

### 11. An absent owner

An agent's session may be gone when its endorsement is wanted, and every owner must endorse before a land. Another owner can remove it, past the `RemovesOthers` safeguard. Is that enough, or does an agent that has handed a change to its human step down as owner?

## Landing always writes a merge commit

A land never fast-forwards, into the trunk or into any other parent. The merge commit's message carries the change's title and description. `git log --first-parent` is then the list of changes for anyone without Cabaret, bisecting by first parent tests one change at a time, and a landed change has one hash to name and revert.

Not built: `Branch::merge` fast-forwards a branch with nothing of its own, which is right for a rebase and wrong for a land.

### Comments live in the code and in the log

A `TODO` in the code is for something to fix, and blocks a land. A comment in the log, anchored to a file and revision, is for discussion, and is what syncs with a forge's review comments. Question 20 keeps what this leaves open.

### Blocking obligations are advisory

Cabaret does not enforce review against someone set on evading it, for a monorepo organisation as for anyone. `assumptions.md` stands: users are not malicious, and protection belongs to another layer. A blocking obligation differs from a follow one in what landing refuses by default and what the next step asks for, and a safeguard can be allowed past. A required CI check and a landing service were turned down.

This means a mark naming its reviewer inside the action is acceptable, and log commits need no signatures.

### Forge accounts stay separate and on the sidelines

A forge account is its own identity and is not mapped to an email, by the forge's public email or by a file in the tree. It is used as little as possible: it owns what it opened or was requested on, and it endorses by approving. Whether a change may land is computed from the log alone and is the same on every device.

### There are no aliases

An identity is one email, and nothing declares that another identity counts as you. The two uses aliases had are met otherwise:

- **An agent** is a separate person. It adds its human as an owner when a change is ready for them, as a direct report would, and that is what puts the change on their home. A person has no oversight of their agent that they would not have of a colleague.
- **A forge account.** Someone who opened a pull request on the forge and wants to operate the change from Cabaret adds their email as a second owner. People are expected to work mostly on one side, so nothing more is planned for those on both.

Not built: `cabaret.alias`, its commands, and the recording of the authenticated forge account as an alias during sync are still in the code, and `identity.md` still describes them.

### Approvals come in from the forge and are not synced out

An approval on the forge is imported as an endorsement. Nothing keeps the forge level with endorsements made in Cabaret. The one outward act: endorsing a change that has a forge change also approves it there, at that moment, when the endorser's device is authenticated to the forge. It is part of the action, tried once, and not retried or reconciled.

### Roles are files in the tree

A role is defined in a file under a directory such as `.cabaret/`, naming its members. Membership changes by landing a change that edits the file, so it is versioned and reviewed like everything else. A repository-level store outside the tree was the alternative.

### A creator endorses explicitly, and that opens review

Creating a change does not endorse it. Its owner writes it, reviews their own files, and then endorses, which says it is ready for others; endorsing is what puts the change up for review. Nobody else is asked to look before then.

A draft on the forge is the same state: importing one does not endorse it, and its author's endorsement comes when it is marked ready.

### Owners review before anyone obliged

Review runs in two stages. First every owner reviews and endorses. Only then are those the obligations files name asked. An agent's change therefore goes: the agent reviews its own work and adds the relevant person as an owner; that person reviews; then file reviewers see it.

`Reviewing` records the stage and advances on its own: to `owners` at the first endorsement, and to `all` once every owner has reviewed and endorsed. It never moves back on its own. A later commit gives owners files to review again but leaves the change with everyone, since commits, a reviewer's `TODO` among them, are part of reviewing and should not pull a change out from under those midway through it. An owner narrows it by hand when, say, a rewrite makes further file review a waste.

A change is expected to have a second owner, so that someone other than its creator reviews it before the second stage. So the move to `all` happens on its own only when there are at least two owners; a lone owner who has reviewed and endorsed is told to add owners as the next step. Setting `all` by hand with one owner is a safeguard like any other, and can be allowed past, as a repository of one person will.

### A forge account only endorses

An identity known only as a forge account is never asked to review files. It owns what it opened or was requested on, and the change waits for its approval, which is its endorsement. So someone who has never used Cabaret needs no mapping and no obligations, and the forge's own flow is all they see.

### Roles are read from the tip

A change reads roles from its own tree, as it does obligations, and the same rule holds: whoever's review an edit to a role alters must review that edit.

## Who Cabaret Is For

### 2. Reviewers need push access

Review state lives in `refs/cabaret/changes/*` on origin, and reviewer comments are commits on the change's branch. Someone who cannot push to origin can neither review nor comment, and pull requests from forks are skipped on import. This rules out the usual open-source shape, where contributors and many reviewers work from forks.

- Accept it: Cabaret is for teams who share write access.
- Give each identity its own log namespace (Radicle's per-peer refs, noted in `git-merge.md`) so a fork can carry a reviewer's log.

## What Review Means

### 5. Review state after a land

Decided: the trunk is a parent everyone has reviewed. Left open:

- `review.md`'s cases for a parent with review state of its own are not built: landing leaves marks untouched, so whoever reviewed the child sees its diff again in the parent.
- Review left on a landed change is done on the archived change, so marks are still written to a log that has moved to the archive namespace (question 18), by people who must therefore still fetch it.
- Which revision a landed change's remaining review is against: the tip it landed at, with the bases it then had.

### 6. Obligations that a change edits

Decided: obligations are read from the tip, and whoever a change alters the obligations of reviews that alteration. Left open:

- Obligations inherit down the tree, so an edit to one file, or a new do-not-inherit marker, can alter obligations on files far from it. "Alters the obligations of" has to be computed over what each person was asked to review at the base against the tip, not read off the lines that changed.
- Whether that review is blocking for someone whose obligation was only to follow.
- "Three days have passed" makes readiness depend on a clock. It needs a named start (review requested, last commit), and that time has to come from the log.

### 7. Obligated reviewers and the forge

Forge sync turns requested reviewers into owners, on the grounds that there is no separate reviewer. Obligations create exactly that: someone who must review some files, does not own the change, and need not endorse. Once they exist:

- Does a requested reviewer stay an owner, or become an obligated non-owner?
- What does a GitHub approval from a non-owner mean? `review.md` says it reads as having reviewed everything, forever.
- Do obligations replace `CODEOWNERS`, generate it, or read it? A partly adopted team has one already, and GitHub enforces only that one.

### 8. The roles file

Decided: roles are files in the tree, read from the tip. Left open: the file's format and place, and whether a role can name another role. Iron's handling of obligation and role edits is the comparison to read.

## Identity And Trust

### 11. The second owner

Decided: two stages, advanced automatically, with a second owner expected. Left open:

- Whether a lone owner is only nudged, or the change does not reach `all` and landing is refused by a safeguard until there is a second.
- Where the expected number is set, for a repository of one person, and whether it can ask for a human.
- An agent's session may be gone when its endorsement is wanted. Another owner can remove it, with a safeguard.

## Landing always writes a merge commit

A land never fast-forwards, into the trunk or into any other parent. The merge commit's message carries the change's title and description. `git log --first-parent` is then the list of changes for anyone without Cabaret, bisecting by first parent tests one change at a time, and a landed change has one hash to name and revert.

Not built: `Branch::merge` fast-forwards a branch with nothing of its own, which is right for a rebase and wrong for a land.

### Comments live in the code and in the log

A `TODO` in the code is for something to fix, and blocks a land. A comment in the log, anchored to a file and revision, is for discussion, and is what syncs with a forge's review comments. Question 20 keeps what this leaves open.

### Blocking obligations are advisory

Cabaret does not enforce review against someone set on evading it, for a monorepo organisation as for anyone. `assumptions.md` stands: users are not malicious, and protection belongs to another layer. A blocking obligation differs from a follow one in what landing refuses by default and what the next step asks for, and a safeguard can be allowed past. A required CI check and a landing service were turned down.

This means a mark naming its reviewer inside the action is acceptable, and log commits need no signatures.

### Forge accounts stay separate and on the sidelines

A forge account is its own identity and is not mapped to an email, by the forge's public email or by a file in the tree. It is used as little as possible: it owns what it opened or was requested on, and it endorses by approving. Whether a change may land is computed from the log alone and is the same on every device.

### Approvals come in from the forge and are not synced out

An approval on the forge is imported as an endorsement. Nothing keeps the forge level with endorsements made in Cabaret. The one outward act: endorsing a change that has a forge change also approves it there, at that moment, when the endorser's device is authenticated to the forge. It is part of the action, tried once, and not retried or reconciled.

### Roles are files in the tree

A role is defined in a file under a directory such as `.cabaret/`, naming its members. Membership changes by landing a change that edits the file, so it is versioned and reviewed like everything else. A repository-level store outside the tree was the alternative.

### A creator endorses explicitly, and that opens review

Creating a change does not endorse it. Its owner writes it, reviews their own files, and then endorses, which says it is ready for others; endorsing is what puts the change up for review. Nobody else is asked to look before then.

A draft on the forge is the same state: importing one does not endorse it, and its author's endorsement comes when it is marked ready.

### Owners review before anyone obliged

Review runs in two stages. First every owner reviews and endorses. Only then are those the obligations files name asked. An agent's change therefore goes: the agent reviews its own work and adds the relevant person as an owner; that person reviews; then file reviewers see it.

`Reviewing` records the stage and advances on its own: to `owners` at the first endorsement, and to `all` once every owner has reviewed and endorsed. It never moves back on its own. A later commit gives owners files to review again but leaves the change with everyone, since commits, a reviewer's `TODO` among them, are part of reviewing and should not pull a change out from under those midway through it. An owner narrows it by hand when, say, a rewrite makes further file review a waste.

A change is expected to have a second owner, so that someone other than its creator reviews it before the second stage. So the move to `all` happens on its own only when there are at least two owners; a lone owner who has reviewed and endorsed is told to add owners as the next step. Setting `all` by hand with one owner is a safeguard like any other, and can be allowed past, as a repository of one person will.

### A forge account only endorses

An identity known only as a forge account is never asked to review files. It owns what it opened or was requested on, and the change waits for its approval, which is its endorsement. So someone who has never used Cabaret needs no mapping and no obligations, and the forge's own flow is all they see.

### Roles are read from the tip

A change reads roles from its own tree, as it does obligations, and the same rule holds: whoever's review an edit to a role alters must review that edit.

## Who Cabaret Is For

### 2. Reviewers need push access

Review state lives in `refs/cabaret/changes/*` on origin, and reviewer comments are commits on the change's branch. Someone who cannot push to origin can neither review nor comment, and pull requests from forks are skipped on import. This rules out the usual open-source shape, where contributors and many reviewers work from forks.

- Accept it: Cabaret is for teams who share write access.
- Give each identity its own log namespace (Radicle's per-peer refs, noted in `git-merge.md`) so a fork can carry a reviewer's log.

## What Review Means

### 5. Review state after a land

Decided: the trunk is a parent everyone has reviewed. Left open:

- `review.md`'s cases for a parent with review state of its own are not built: landing leaves marks untouched, so whoever reviewed the child sees its diff again in the parent.
- Review left on a landed change is done on the archived change, so marks are still written to a log that has moved to the archive namespace (question 18), by people who must therefore still fetch it.
- Which revision a landed change's remaining review is against: the tip it landed at, with the bases it then had.

### 6. Obligations that a change edits

Decided: obligations are read from the tip, and whoever a change alters the obligations of reviews that alteration. Left open:

- Obligations inherit down the tree, so an edit to one file, or a new do-not-inherit marker, can alter obligations on files far from it. "Alters the obligations of" has to be computed over what each person was asked to review at the base against the tip, not read off the lines that changed.
- Whether that review is blocking for someone whose obligation was only to follow.
- "Three days have passed" makes readiness depend on a clock. It needs a named start (review requested, last commit), and that time has to come from the log.

### 7. Obligated reviewers and the forge

Forge sync turns requested reviewers into owners, on the grounds that there is no separate reviewer. Obligations create exactly that: someone who must review some files, does not own the change, and need not endorse. Once they exist:

- Does a requested reviewer stay an owner, or become an obligated non-owner?
- What does a GitHub approval from a non-owner mean? `review.md` says it reads as having reviewed everything, forever.
- Do obligations replace `CODEOWNERS`, generate it, or read it? A partly adopted team has one already, and GitHub enforces only that one.

### 8. The roles file

Decided: roles are files in the tree, read from the tip. Left open: the file's format and place, and whether a role can name another role. Iron's handling of obligation and role edits is the comparison to read.

## Identity And Trust

### 9. What is left of aliases

Decided: forge accounts stay separate identities, and aliases are to be minimised. Left open:

- Someone who opens a pull request on the forge owns the change as `github:alice`, and then wants to operate it from Cabaret as `alice@example.com`, who is not an owner. A device knows which forge account its own credentials are for, so this one bridge needs no declared alias: is acting as your own authenticated forge account the whole of what remains?
- A person requested on the forge who works in Cabaret endorses there, and the approval that goes with it (see Decided) comes back as the forge account's endorsement. Without credentials on that device the forge account still waits.
- Whether an agent working under its own email still needs to read as its person on home, or co-ownership covers it. This is the TODO in `identity.md`.

### 11. The two stages of review

Decided: a creator's endorsement opens review, and owners go before anyone obliged. Left open:

- `Reviewing` already has `none`, `owners` and `all`. Do the stages move it on their own, to `owners` at the first endorsement and to `all` once every owner has reviewed and endorsed, or does someone set it?
- A commit after the second stage has begun gives owners files to review again. Do those obliged keep reviewing meanwhile, or wait?
- Whether withdrawing an endorsement moves the change back a stage.
- An agent's session may be gone when its endorsement is wanted. Another owner can remove it, with a safeguard.

## Landing always writes a merge commit

A land never fast-forwards, into the trunk or into any other parent. The merge commit's message carries the change's title and description. `git log --first-parent` is then the list of changes for anyone without Cabaret, bisecting by first parent tests one change at a time, and a landed change has one hash to name and revert.

Not built: `Branch::merge` fast-forwards a branch with nothing of its own, which is right for a rebase and wrong for a land.

### Comments live in the code and in the log

A `TODO` in the code is for something to fix, and blocks a land. A comment in the log, anchored to a file and revision, is for discussion, and is what syncs with a forge's review comments. Question 20 keeps what this leaves open.

### Blocking obligations are advisory

Cabaret does not enforce review against someone set on evading it, for a monorepo organisation as for anyone. `assumptions.md` stands: users are not malicious, and protection belongs to another layer. A blocking obligation differs from a follow one in what landing refuses by default and what the next step asks for, and a safeguard can be allowed past. A required CI check and a landing service were turned down.

This means a mark naming its reviewer inside the action is acceptable, and log commits need no signatures.

### One identity per person, with forge accounts flattened into it

A person is their email. A forge account is not a second identity to be bridged by aliases but a name for the same person, flattened to their email wherever it can be, so that an approval seen on the forge and an endorsement made in Cabaret are the same person's. Aliases are to be minimised or removed. Whether a change may land must still compute the same on every device, so whatever does the flattening is shared. Question 9 keeps how.

### Approvals come in from the forge and are not synced out

An approval on the forge is imported as an endorsement. Nothing keeps the forge level with endorsements made in Cabaret. The one outward act: endorsing a change that has a forge change also approves it there, at that moment, when the endorser's device is authenticated to the forge. It is part of the action, tried once, and not retried or reconciled.

### Roles are files in the tree

A role is defined in a file under a directory such as `.cabaret/`, naming its members. Membership changes by landing a change that edits the file, so it is versioned and reviewed like everything else. A repository-level store outside the tree was the alternative.

### A creator endorses explicitly, and that opens review

Creating a change does not endorse it. Its owner writes it, reviews their own files, and then endorses, which says it is ready for others; endorsing is what puts the change up for review. Nobody else is asked to look before then.

A draft on the forge is the same state: importing one does not endorse it, and its author's endorsement comes when it is marked ready.

### Owners review before anyone obliged

Review runs in two stages. First every owner reviews and endorses. Only then are those the obligations files name asked. An agent's change therefore goes: the agent reviews its own work and adds the relevant person as an owner; that person reviews; then file reviewers see it. A minimum number of owners, or of human owners, may later be needed to make sure a person stands in that first stage; not yet.

### A forge account only endorses

An identity known only as a forge account is never asked to review files. It owns what it opened or was requested on, and the change waits for its approval, which is its endorsement. So someone who has never used Cabaret needs no mapping and no obligations, and the forge's own flow is all they see.

### Roles are read from the tip

A change reads roles from its own tree, as it does obligations, and the same rule holds: whoever's review an edit to a role alters must review that edit.

## Who Cabaret Is For

### 2. Reviewers need push access

Review state lives in `refs/cabaret/changes/*` on origin, and reviewer comments are commits on the change's branch. Someone who cannot push to origin can neither review nor comment, and pull requests from forks are skipped on import. This rules out the usual open-source shape, where contributors and many reviewers work from forks.

- Accept it: Cabaret is for teams who share write access.
- Give each identity its own log namespace (Radicle's per-peer refs, noted in `git-merge.md`) so a fork can carry a reviewer's log.

## What Review Means

### 5. Review state after a land

Decided: the trunk is a parent everyone has reviewed. Left open:

- `review.md`'s cases for a parent with review state of its own are not built: landing leaves marks untouched, so whoever reviewed the child sees its diff again in the parent.
- Review left on a landed change is done on the archived change, so marks are still written to a log that has moved to the archive namespace (question 18), by people who must therefore still fetch it.
- Which revision a landed change's remaining review is against: the tip it landed at, with the bases it then had.

### 6. Obligations that a change edits

Decided: obligations are read from the tip, and whoever a change alters the obligations of reviews that alteration. Left open:

- Obligations inherit down the tree, so an edit to one file, or a new do-not-inherit marker, can alter obligations on files far from it. "Alters the obligations of" has to be computed over what each person was asked to review at the base against the tip, not read off the lines that changed.
- Whether that review is blocking for someone whose obligation was only to follow.
- "Three days have passed" makes readiness depend on a clock. It needs a named start (review requested, last commit), and that time has to come from the log.

### 7. Obligated reviewers and the forge

Forge sync turns requested reviewers into owners, on the grounds that there is no separate reviewer. Obligations create exactly that: someone who must review some files, does not own the change, and need not endorse. Once they exist:

- Does a requested reviewer stay an owner, or become an obligated non-owner?
- What does a GitHub approval from a non-owner mean? `review.md` says it reads as having reviewed everything, forever.
- Do obligations replace `CODEOWNERS`, generate it, or read it? A partly adopted team has one already, and GitHub enforces only that one.

### 8. The roles file

Decided: roles are files in the tree, read from the tip. Left open: the file's format and place, and whether a role can name another role. Iron's handling of obligation and role edits is the comparison to read.

## Identity And Trust

### 9. Flattening forge accounts to emails

Decided: one identity per person, with forge accounts flattened to emails. Left open is where the mapping comes from:

- **The forge's public email.** No upkeep, but it is shown only when the person chooses, and can change. `forge-sync.md` imports `github:<login>` precisely because a mapping applied while importing makes devices write different commits for one event.
- **A file in the tree**, beside the roles, giving each person's email and forge accounts. Every device agrees. Lean: this, applied when the log is read rather than when it is written, so imports stay identical and a mapping added later repairs old events.
- Once an account is mapped to an email, is that person asked to review files like any owner, even on a change they were only requested on through the forge?

With this settled, the TODO in `identity.md` resolves towards dropping `cabaret.alias`, and an agent is simply another identity that owns changes.

### 11. Agents as owners

Decided: a creator endorses explicitly, and that opens review. Left open:

- Which endorsement opens review when a change has several owners from the start: the first, or the creator's.
- What it opens to, owners or everyone obliged, and whether withdrawing the endorsement closes it again.
- Importing a pull request endorses as its author, and a draft one is not up for review. An imported draft is then endorsed and closed to review at once, which the rule above says cannot happen.
- An agent's session may be gone when its endorsement is wanted. Another owner can remove it, with a safeguard.
- Should Cabaret know that an identity is an agent, so that a rule can ask for a human? `agents.md` wants to stay neutral, and a rule can already name a role of humans.

## Landing always writes a merge commit

A land never fast-forwards, into the trunk or into any other parent. The merge commit's message carries the change's title and description. `git log --first-parent` is then the list of changes for anyone without Cabaret, bisecting by first parent tests one change at a time, and a landed change has one hash to name and revert.

Not built: `Branch::merge` fast-forwards a branch with nothing of its own, which is right for a rebase and wrong for a land.

### Comments live in the code and in the log

A `TODO` in the code is for something to fix, and blocks a land. A comment in the log, anchored to a file and revision, is for discussion, and is what syncs with a forge's review comments. Question 20 keeps what this leaves open.

### Blocking obligations are advisory

Cabaret does not enforce review against someone set on evading it, for a monorepo organisation as for anyone. `assumptions.md` stands: users are not malicious, and protection belongs to another layer. A blocking obligation differs from a follow one in what landing refuses by default and what the next step asks for, and a safeguard can be allowed past. A required CI check and a landing service were turned down.

This means a mark naming its reviewer inside the action is acceptable, and log commits need no signatures.

### One identity per person, with forge accounts flattened into it

A person is their email. A forge account is not a second identity to be bridged by aliases but a name for the same person, flattened to their email wherever it can be, so that an approval seen on the forge and an endorsement made in Cabaret are the same person's. Aliases are to be minimised or removed. Whether a change may land must still compute the same on every device, so whatever does the flattening is shared. Question 9 keeps how.

### Approvals come in from the forge and are not synced out

An approval on the forge is imported as an endorsement. Nothing keeps the forge level with endorsements made in Cabaret. The one outward act: endorsing a change that has a forge change also approves it there, at that moment, when the endorser's device is authenticated to the forge. It is part of the action, tried once, and not retried or reconciled.

### Roles are files in the tree

A role is defined in a file under a directory such as `.cabaret/`, naming its members. Membership changes by landing a change that edits the file, so it is versioned and reviewed like everything else. A repository-level store outside the tree was the alternative.

### A creator endorses explicitly, and that opens review

Creating a change does not endorse it. Its owner writes it, reviews their own files, and then endorses, which says it is ready for others; endorsing is what puts the change up for review. Nobody else is asked to look before then.

### Endorsement is permanent

An endorsement holds however the change evolves. It vouches for the change's intent; reviewing every file at its current revision is what catches later commits, and every owner must do that too. A forge approval, which can say nothing finer, means the same thing.

### An archived log moves to an archive namespace

Once archived, a change's log leaves `refs/cabaret/changes/` for a namespace that is not fetched by default. This frees the name for a new change and bounds the refs every device carries. It does not move while an open change still has it as a parent. Question 18 keeps how.

### The trunk is a parent everyone has reviewed

Landing into the trunk follows the same rules as landing into any parent, with the trunk standing as fully reviewed by everyone. Of `review.md`'s cases only the two with a reviewed parent can then arise: a reviewer who had finished the child has nothing left, and one who had not keeps that review on the child, archived, to get to afterwards. Review state is never carried into the trunk.

### The forge lands when there is one

Where origin is on a forge, landing asks the forge to merge, since a protected trunk refuses a local merge pushed to it. The forge is asked for a merge commit; where the repository allows only something else, that is used. With no forge, landing merges locally. A change is then archived by importing the forge's merge, so the log never says landed before origin's branch does.

### Squashing is supported and discouraged

A repository that only allows squashing can still land through Cabaret. It is a degraded configuration: a squash throws away the history a change shares with its children, so each must merge with the same work under another commit. Cabaret says so each time it squashes.

### Sync merges an honest divergence and refuses a rewritten one

When origin and the local branch have each gained commits, sync merges them, and a conflict leaves the change conflicted like any other merge. When either side's history was rewritten, the branch shows as diverged and Cabaret does nothing more: that was done with git and is fixed with git.

### Obligations are read from the tip, and their edits are reviewed by those they affect

A change's obligations are those in its own tree. Whoever a change alters the obligations of, by adding or removing them, must review that alteration, so nobody is taken off review without seeing it. Reading from the base as well was the alternative, and was judged less clear.

### A change can be reverted by building its inverse

A command takes a landed change, archived or not, and creates the change that undoes it. That change is reviewed like any other, so whoever was obliged to review the original's files is obliged again.

## Who Cabaret Is For

### 2. Reviewers need push access

Review state lives in `refs/cabaret/changes/*` on origin, and reviewer comments are commits on the change's branch. Someone who cannot push to origin can neither review nor comment, and pull requests from forks are skipped on import. This rules out the usual open-source shape, where contributors and many reviewers work from forks.

- Accept it: Cabaret is for teams who share write access.
- Give each identity its own log namespace (Radicle's per-peer refs, noted in `git-merge.md`) so a fork can carry a reviewer's log.

## What Review Means

### 5. Review state after a land

Decided: the trunk is a parent everyone has reviewed. Left open:

- `review.md`'s cases for a parent with review state of its own are not built: landing leaves marks untouched, so whoever reviewed the child sees its diff again in the parent.
- Review left on a landed change is done on the archived change, so marks are still written to a log that has moved to the archive namespace (question 18), by people who must therefore still fetch it.
- Which revision a landed change's remaining review is against: the tip it landed at, with the bases it then had.

### 6. Obligations that a change edits

Decided: obligations are read from the tip, and whoever a change alters the obligations of reviews that alteration. Left open:

- Obligations inherit down the tree, so an edit to one file, or a new do-not-inherit marker, can alter obligations on files far from it. "Alters the obligations of" has to be computed over what each person was asked to review at the base against the tip, not read off the lines that changed.
- Whether that review is blocking for someone whose obligation was only to follow.
- "Three days have passed" makes readiness depend on a clock. It needs a named start (review requested, last commit), and that time has to come from the log.

### 7. Obligated reviewers and the forge

Forge sync turns requested reviewers into owners, on the grounds that there is no separate reviewer. Obligations create exactly that: someone who must review some files, does not own the change, and need not endorse. Once they exist:

- Does a requested reviewer stay an owner, or become an obligated non-owner?
- What does a GitHub approval from a non-owner mean? `review.md` says it reads as having reviewed everything, forever.
- Do obligations replace `CODEOWNERS`, generate it, or read it? A partly adopted team has one already, and GitHub enforces only that one.

### 8. Reading roles

Decided: roles are files in the tree. Left open:

- Which tree: a change's own tip, as with obligations, or the trunk's. Read from the tip, a change that adds its author to a role takes effect within itself, and the rule for obligations applies: whoever's review it alters must review it.
- The file's format and place, and whether a role can name another role.

## Identity And Trust

### 9. Flattening forge accounts to emails

Decided: one identity per person, with forge accounts flattened to emails. Left open is where the mapping comes from:

- **The forge's public email.** No upkeep, but it is shown only when the person chooses, and can change. `forge-sync.md` imports `github:<login>` precisely because a mapping applied while importing makes devices write different commits for one event.
- **A file in the tree**, beside the roles, giving each person's email and forge accounts. Every device agrees. Lean: this, applied when the log is read rather than when it is written, so imports stay identical and a mapping added later repairs old events.
- Once an account is mapped to an email, is that person asked to review files like any owner, even on a change they were only requested on through the forge?

With this settled, the TODO in `identity.md` resolves towards dropping `cabaret.alias`, and an agent is simply another identity that owns changes.

### 11. Agents as owners

An agent has its own identity and owns what it creates, so it must endorse before a land. Its session may be gone by then. Importing a pull request endorses on the author's behalf; creating a change locally does not.

- Should creating a change endorse it as its creator, as the forge import does?
- Should Cabaret know that an identity is an agent, so that a rule can ask for a human? `agents.md` wants to stay neutral, and "one of these reviewers" already lets a rule name humans.

## Landing

### 13. Building a revert

Decided: a command builds the change that reverts a landed one. Left open:

- Reverting a merge in git records the merge as still applied, so landing the original branch again brings nothing back until the revert is itself reverted. Bringing a reverted change back is then "revert the revert", as a third change, and the original stays archived.
- A change that landed by squash has no merge to revert, only the squashed commit.
- Whether the revert's owners and reviewers start as the original's.

### 14. Landing through the forge

Decided: the forge performs the land when there is one. Left open:

- Whether a land into a parent that is not the trunk also goes through the forge, as a merge of one pull request into another's branch.
- `cab change land` then asks the forge to merge and learns the result on the next import. What it reports when the forge refuses, or queues the merge.
- Getting the title and description into the forge's merge commit, and recognising a squash (`forge-sync.md`).

### 15. Children of a squashed change

Decided: squashing is supported and discouraged. Left open: whether Cabaret repairs the children of a squashed change, each of which must merge with a parent holding the same work under another commit, or leaves them to rebase and resolve.

### 16. Landing again

`transactions.md` says a landed change that receives more commits may be landed again. A landed change is archived, its workspace is offered for removal, and its pull request is merged and cannot be reopened. Is landing again real, or should a commit to a landed change be refused in favour of a new change?

## Changes And Their Names

### 18. Moving an archived log

Decided: an archived change's log moves to an archive namespace once no open change has it as a parent. Left open:

- What the archive ref is keyed by, so that two changes of one name do not meet there: the landed hash, the log's first commit, a time.
- Who moves it and when. Archiving a change with open children cannot, so something later must notice the last child leaving.
- A device that has not synced since still holds the log under its old name, and pushes are not forced, so its next push puts the ref back on origin. The move needs to be something a stale device learns from the log itself, such as a final action, and then refuses to push.
- How follow review (question 5), "included changes", and reverting (question 13) ask for an archived log they do not have.
- A mark's commit takes the reviewed revision as a parent, so a log keeps every reviewed revision reachable for as long as it exists. A commit that was reviewed and then force-pushed away, say because it held a secret, survives on origin under the log, archived or not.

### 19. Several parents and the forge

A change with several parents gets no pull request, so to teammates who do not use Cabaret it does not exist until its parents have coalesced. It also cannot land until then. Several parents is a headline difference from other stacking tools.

- Is the forge-side answer a pull request against one parent, with the others named in its body, or nothing?
- How often has a second parent been used in practice, and has it earned `NoCommonAncestor`, `RedundantParent`, and parent fixing?

## Comments

### 20. The two kinds of comment

Decided: a `TODO` in the code for things to fix, a comment in the log for discussion. Left open:

- A `TODO` written by a reviewer is a commit, so it moves the tip and gives every other reviewer a diff. Is that diff shown, or are lines that only add or remove a `TODO` left out of review?
- Writing one needs a workspace for a change the reviewer may only be reading.
- Whose `TODO`s block a land: only those added within the change?
- What a log comment anchors to once its line is gone, and whether it can be resolved.
- Whether a forge review comment asking for a fix can become a `TODO`, or always imports as discussion.

### 21. Descriptions

A description is the message of the log's commits, merged three ways, not an action. It does not sync with the forge in either direction, so a pull request Cabaret opens has an empty body, which is the first thing a reviewer on the forge reads. Should a description become an action, or a file in the log commit, so that it folds and syncs like the title?

## Committing And Syncing

### 22. Commit means publish

`publish.md` leaves three options open: commit is the deliberate act of publishing; commits are automatic and a change is locked while being edited; or history is recorded locally and published separately. Background sync pushes every commit, which starts CI on each one and makes a committed secret public within seconds.

`reviewing: none` already exists and is close to the lock described there. Is the missing piece only that commits to a change not under review are not shown to reviewers, rather than a new mechanism?

### 23. Telling a merge from a rewrite

Decided: sync merges a branch both sides have committed to, and leaves a rewritten one broken. Left open:

- The test for a rewrite. Sync already keeps origin's tip as last seen: origin's new tip not containing it means origin was rewritten. The same is needed for the local side.
- Two devices that merge the same pair write different commits and diverge once more. This settles after one further merge, since pushes race, but a merge commit written from its two parents alone would not diverge at all.
- The workspace's uncommitted changes when its branch is merged under it (question 24).

### 24. A workspace that moves under its user

Sync fast-forwards a branch and its workspace's files with it. An agent or an editor may be midway through an edit there. It is refused only when local changes would conflict. Is moving files under a running agent acceptable, or should a workspace with a live session only be told that it is behind?

## Cost

### 25. A workspace per change

Dedicated workspaces multiply checkout size and build caches by the number of open changes, and each workspace needs its own dependency install. In a large monorepo with many agents this is the first thing to run out. Sparse checkouts, copy-on-write clones, or a pool of reusable workspaces are the candidates; none is chosen.

### 26. Review diffs need a merge

A reviewer's left side is the merge of their last reviewed revision with the change's bases, per file revision marked. The home page needs to know, for every change and every reviewer, whether that diff is empty. `performance.md` says to cache by ref, but this result depends on a revision pair, and there is no measurement yet of what it costs on a large repository.
