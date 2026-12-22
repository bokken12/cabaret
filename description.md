Log format v3. It stores three things that cannot be recovered later: which change a land went into, which pull request an imported event is of, and where that event comes among those of its second, which is as finely as GitHub tells time. Logs in earlier formats read as not saying.

Nothing goes by them yet: the changes on this one do, each on its own. A format is frozen once written, so what is stored is worth the closest look: the `into` of `land`, and `forge-event`, now `{"id":…,"forge-change":12,"nth":1}`.

Once this lands, every Cabaret that reads this repository has to be updated, since an older one refuses a log holding any v3 commit.

- Edits of a pull request's body are counted apart from its other events, as GitHub does not say how the two interleave. Neither sets what the other does.
- On "Opening a pull request opens its change", as it changes the same code.
- `eggbeater-create-dr5bkgq0` pins the hash of a commit importing a forge event, which this alters: whichever lands second needs that test updated.