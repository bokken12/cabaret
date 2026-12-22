A change's log outlives its branch, so once `fix` is merged and its branch deleted, git allows a branch `fix/typo`. Its log could not be kept, though, as a ref `changes/fix` is in the way of `changes/fix/typo`, and sync failed whole on every device that met the pair until `fix`'s log was archived.

Log refs now hold the id with `/` as `%2F` and `%` as `%25`, so none is under another. Ids with neither, which generated ones never have, keep the refs they had. The archive's tree, which wrote `/` as `:` for the same reason, uses the same name; no archive exists yet.

There is no migration, as agreed: a log already kept at a ref with a `/` is refused by name, and one an older Cabaret pushes there fails everyone's sync. This repository has none. `docs/log.md` gives the refs as `changes/<name>`, which now leaves out the escaping.

On the archive's format change, as both edit one line of a test fixture.