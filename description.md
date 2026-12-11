Check parents with the unfixed-parents safeguard everywhere

create, unarchive and add_parent now check the edited change's parents with check_parents_fixed, which now takes the metadata to check so it sees edits made within the transaction. The archived-parents and redundant-parent safeguards are gone: their cases refuse as unfixed-parents, with its message naming what the parents would be fixed to. unarchive and create now also refuse redundant parents, and add_parent refuses whenever the resulting parents are unfixed, including when an existing parent becomes an ancestor of the new one.

remove_parent no longer checks for parents without a common ancestor: removing a parent cannot shrink the ancestors the rest share.