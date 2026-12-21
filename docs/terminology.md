# Terminology

Brainstorming proper terminology for Cabaret

## Reviewable Unit

What should one call the item which can be reviewed?

- GitHub calls this a "pull request (PR)"
- Iron calls this a "feature"
- Critique calls this a "change list (CL)"

People probably come in most familiar with GitHub terminology, although I'm a bit partial to descriptive words like "feature" over acronyms, but some people think of that as being a more precise term which might not include e.g. a bug fix.

Possibly something like a "change" following JJ might be reasonable? Although if it doesn't always line up 1:1 with JJ changes that could be confusing.

Tentative: I'm going to call this a "change" - and in a future JJ backend I think a JJ change would line up 1:1 with a Cabaret change. If this turns out badly, my second choice is "feature".

### Forge counterpart

What should one call the forge-side object a change syncs with — GitHub's "pull request", GitLab's "merge request"?

It is the external equivalent of a change, so: a "forge change" (`ForgeChange`, numbered by `ForgeChangeId`). PR/MR vocabulary stays confined to code that speaks a specific forge's API. Likewise the branch a forge change merges into is its "parent", not its "base" — in Cabaret a change's base is the commit its diff is computed against, and the forge's target branch is the counterpart of the change's parent.

## Groups

What should one call a set of people responsible for review?

- GitHub calls this a "team"
- Iron calls this a "role"

I'm pretty ambivalent here - both seem like good short names, but "team" maybe implies a certain organizational meaning that is not always true.

Tentative: I'm going to call this a "role". If this turns out badly, my second choice is "group".

## Endorsement

What should one call a successful review? (not just passing file review, but the explicit action from owners)

- GitHub calls this "approve"
- Iron calls this "second"
- Critique calls this "looks good to me (LGTM)"

To me "approve" seems like the clearest here, although maybe "second" emphasizes a slightly different meaning and I should think if there's a clearer way to have that? Maybe something like "vouch"?

"approve" would be the cleanest map onto GitHub, but I don't really like the implication. To "approve" feels passive, as if you might be only so-so about it, which is more like what I want for regular reviewers.

Tentative: I'm going to call this "endorse" because "a" for "approve" already means "archive".

## Requirements

What should one call requirements to review code?

- GitHub and Critique call this "ownership"
- Iron calls this "obligations"

In general I like the implications of "obligations" more than that of "ownership". Owning things sounds good, like it makes you important and should be encouraged. In contrast obligations sounds like you have created for yourself a task and a responsibility, which I think is more how people should feel about it. On the other hand the word "obligation" feels imperfect to me - slightly outside of common parlance.

## Landing

What should one call the final step after approval?

- GitHub just calls this "merge" like git
- Iron calls this "release"
- Critique calls this "submit"

Also fairly happy with any of these, although I think "release" perhaps falsely implies rollout, and "submit" perhaps falsely implies a merge queue.

Tentative: I'm going to call this "land". If this turns out badly, my second choice is "merge".

## Comments

What should signify an inline comment needing to be addressed?

- Iron uses "CR", and "XCR" once it has been addressed and awaits its author's confirmation
- "TODO" is more universally acknowledged, but already marks ordinary work left for later, which shouldn't hold up review

Decided: "CR" and "XCR", as in Iron.

## The landing page

What should one call the page surveying your reviews, changes, and workspaces?

- Iron calls this "todo"
- Graphite calls this "inbox"
- Gerrit has a "dashboard" with an "attention set"

"todo" would read as a list of CRs, so I need a new name. I'm thinking "home", although I could be persuaded to "inbox"

## Working trees

What should one call a working tree of the repository, each holding a checked-out change?

- git calls this a "worktree"
- Iron calls this a "workspace"
- VS Code also says "workspace", for the folder(s) a window has open

"workspace" feels like the natural word as opposed to "worktree" feeling like a bespoke git-ism

## The remote

What should one call the repository changes are shared through — where fetches read from and lands end up?

- git calls it a "remote", conventionally named "origin"
- hg calls it a "path", conventionally named "default"

Maybe I'll stick with "origin" by default?

## Abandoning

What should one call setting a change aside without landing it?

- GitHub calls this "close"
- Iron calls this "archive"
- Gerrit calls this "abandon"

I kind of like "archive" as most explicitly representing what happens.

## Exchanging with origin

What should one call moving state between this clone and origin?

- git splits it by direction: "fetch"/"pull" inbound, "push" outbound
- fossil has one word, "sync", and autosyncs by default
- hg has symmetric but manual "pull"/"push"

Tentative: "fetch" would best match git, but since Cabaret does much more on this action I kind of like "sync".

# Versions

I like JJ's "revision" over git's "commit", the commit feels like the action
