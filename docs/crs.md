# CRs

"CRs" are code review comments, left inline inside code comments in the style of Iron. They have a specific format:

```
// CR(A): A leaves feedback for owners

// CR(A for B): A leaves feedback for B
```

Responses can be written inline, prefixing an "X" to indicate the CR has been handled:

```
// XCR(A for B): left feedback for B
//
// B: response to A
```

This workflow can continue, passing responsibility back and forth, until one party accepts the other's resolution, deleting the comment. All CRs/XCRs in a change must be handled before it can land. One can also write non-blocking CRs

```
// CR-soon(A): feedback A thinks we should get to soon, but need not block

// CR-someday(A): feedback A thinks we might get to eventually
```

This mode of inline commenting has a number of conveniences compared to comments on most forges:

1. **Comments cannot become detached.** Since comments are a first-class part of the code, there's no difficulty in linking them to the code they refer to as it changes. Even if it moves files completely, the CR can simply come with it.
2. **Comments don't get lost.** When the perfect is the enemy of the good, it's easy to convert a CR into a CR-someday, keeping the intent in the code. This is harder with forge comments, which often get lost after merging.
3. **Comments are in-editor.** There's no separation of surfaces between when you're writing vs commenting on code, so you can fix a typo yourself just as easily as and in the same place as you would comment on it.

It also plays well with the diff-based incremental review that Cabaret encourages, since in an ordinary discussion, after reviewing, the next diff you see will just be the response to your CR both in the comment and the code changes that go along with it.

Nonetheless, it should be noted that turning all of these comments into commits in the code can increase the number of tip changes, putting strain on over-eager CI. This is worth some care. It also requires that everyone have commit access to the relevant branches.
