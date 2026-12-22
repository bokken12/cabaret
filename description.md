An archived change is read where its log says archiving left it, whatever has become of its branch. Follow review now reaches someone who first syncs after a land, and survives a forge or a person deleting the merged branch. Before, home only knew of local branches, and sync never makes one for an archived change.

- `changes()` is every local branch, plus every archived change whose log records its tip. An open change with no branch still counts as deleted.
- Unarchiving a change whose branch is gone makes one where archiving left it.
- Creating a change under an archived one's name is refused even with its branch gone, as it would take up the old log.
- Checking out an archived change with no branch is refused.
- GitHub reports a merge as merged and then closed. The close names no tip and leaves the merge's in place.

Archives recorded in v1 name no tip, so those changes still need their branch.
