# Log Evolution

How the stored form of a change's log is allowed to change, and why it is done this way. The code is `crates/types/src/log.rs` and its `log/vN.rs` modules, with the reading and writing of log commits in `crates/lib/src/transaction/log.rs`.

## The Guarantee

Log commits enter git history and stay there, so the guarantee runs in one direction only:

- **Every future Cabaret reads every log ever written.** This is absolute.
- **An older Cabaret need not read a newer log.** It must notice that it cannot, refuse the operation, and say that a newer Cabaret is needed. It must never misread one silently.

The refusal is allowed to be wide. Whatever operation meets an unreadable log commit fails as a whole, even one that touches many changes, such as a sync. Narrowing that was judged not worth any complexity.

## The Scheme

The unit of versioning is the **log commit**. It is the largest unit that can carry a version, because one log is a merge of commits written by different Cabarets at different times. A transformation across a whole log therefore cannot be a format change; it could only be a pass in the fold.

- A log commit names its format in a `format` file in its tree. A commit with no such file is not a log commit, and is refused.
- Each format has a module, `log::v1`, `log::v2` and so on, holding the types exactly as that format stores them. A format's module is frozen once any Cabaret has written it.
- Each format after the first comes with a conversion from the format before it. Reading parses a commit in the format it names and converts forward until it reaches the latest.
- Everything outside reading works only with the latest format's types. `LogAction` is the latest format's action.
- Writing always uses the latest format.

This follows OCaml stable types as used at Jane Street: `Stable.V1`, `Stable.V2` with a `V1 → V2` conversion, and `type t = Stable.V2.t`. The appeal is that there are no evolution rules to remember. A new format may add, remove, rename, split or combine anything inside a log commit, because the conversion is an arbitrary function over the whole commit's actions. The cost is that the code keeps every old format's types forever.

## Adding A Format

1. Add `log/vN.rs` with the new types, restating those that did not change, and a conversion from the previous format's actions.
2. Add the variant to `Format`, the name it is stored under, and its arm in `log::parse`.
3. Point `LogAction` and `render` at the new module. Drop whatever the previous module only needed while it was the latest, such as `Serialize`.
4. In `crates/types/tests/unit/log.rs`, leave the previous format's stored lines as they are and add the new format's.
5. Anything a new format changes outside the actions file, such as which files a log commit holds, is dispatched on `Format` in `crates/lib/src/transaction/log.rs`.

## The Formats

- **v1** is the first.
- **v2** has an archive record the tip it left the change at, a land take the landed revision as a parent, and a mark name the land it is review of. A log then keeps all that reading an archived or landed change takes, whatever becomes of its branch. An archive read from v1 names no tip.
- **v3** has a land name the change it was into, and the `forge-event` file say which forge change the event is of and its place among that one's events of the same second, as JSON beside the id. All three are lost otherwise: a change can be reparented past its land, two pull requests can share a branch, and a forge tells time in seconds. Read from an earlier format, they are unknown.

## What Keeps It Honest

- **Stored lines under test.** The types test holds every action of every format as the text logs hold it, with a snapshot of what each is read as. Those lines are only ever added, never edited. A refactor that would change what is stored fails there.
- **Unknown fields are refused.** Every stored type denies unknown fields, so text that does not match its format fails to parse instead of losing data.
- **Unknown formats are refused by name**, with the message that tells the user to get a newer Cabaret.
- **The archive names its own format**, in a `format` file at the root of its tree, and is refused the same way. It holds log heads as they are, so a new log format is no new archive format; only a new layout of the tree is.

## Alternatives Considered

- **Protobuf and similar.** Rejected. Evolution is limited to what field-number rules allow, and unknown fields are skipped silently, which is the opposite of the refusal wanted here. JSON lines also stay readable with plain git.
- **A version on each action**, in addition to or instead of the one on the commit. It would let an older Cabaret keep reading commits that use nothing new, and would let one action change without restating the others. Rejected as redundant: the commit's format already determines how every action in it is stored, and wide refusal is acceptable. One mechanism is easier to reason about than two.
- **An open set of actions**, where an unknown action is the signal to upgrade. Rejected for the same reason. An unknown action in a known format is corruption.

## Known Gaps

- **Forge commits.** Importing a forge event is meant to write the identical commit on every device. Cabarets on different formats write different commits for the same event. The fold counts only the first of them, so the event happens once, though where they differ in content, which is first is down to their hashes.
- **Fold semantics.** The order commits fold in and what each action does are not storage, so no format guards them. A format can be bumped to gate such a change, but the fold must then keep the old behaviour for commits in old formats.
- **Unknown files.** A log commit holding a file Cabaret does not know is read as if the file were absent. Only `format` is checked.
