Six tests passed whatever the code they name did: they read the wrong line of a page, set up changes skipped for another reason, compared a dump that leaves out what they are about, or had the fixture do the work. Each now fails when that code is broken.

`change_page_offers_its_actions` checked only the page's closing tags; `what_a_change_page_shows_is_changed_where_it_stands` covers the actions.

`archived_parent_without_branch_can_be_fixed_past` never fixes a parent either. It is left alone, since fixing past such a parent fails today and archiving is being reworked.