A name in a `CR`'s parentheses may be a role's, standing for everyone in it: `CR(joel)` is signed by them, `CR(alice@example.com for storage)` asks each of them, and `XCR(joel)` asks them to confirm. For a role of several, any one of them may act.

- Roles are read from the change's own tip, as obligations read them, so a change sees a role once it is based on it.
- A name no role has is an identity, as before. When the role files cannot be read, no name is a role's; the change's obligations report what is wrong.

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
