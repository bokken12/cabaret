# Web performance

Pages should feel instant on a repository with thousands of changes. Most slow pages are not slow at something hard: they do work nobody asked for, or work already done.

## Principles

- **Do what the page shows, and no more.** The cost of a page should follow what is on it, not how many changes the repository has. A page about one change reads that change and its relatives. Only home, and pickers, may read them all.
- **Load choices once asked.** A menu of every change, person or file belongs on the page its button opens (see `View::Edit`), not hidden in every page that has the button. Hidden markup is still computed, sent and parsed.
- **Ask once.** Each method of `Cabaret` is a transaction of its own, and transactions share little of what they read. Calling one per item of a list reads the same logs again for each. Add or widen a method so that one returns all a page needs, as `open_changes` returns names along with ids.
- **Keep what cannot have changed.** Nearly everything is a function of commits and refs. In order of preference, keep a result by:
  1. the commits it was computed from, such as a base and tip. It is never wrong, so it can live on disk and outlast the process.
  2. where the refs pointed. It is right until one moves. Read the refs before computing, so that one moving meanwhile costs a recomputation rather than leaving a stale answer.

  Do not keep things for a length of time: that is both stale and slow. What depends on more, such as the clock, the viewer or files on disk, has that in its key or is not kept.
- **Fix the work before hiding it.** Prefetching, spinners and background rendering make waste harder to see, and the server still pays for it. Reach for them once what remains is needed.

## Finding what is slow

- Measure on a large repository. With ten changes, everything is fast.
- Time a page several times, since the first load fills caches, then again after a ref moves. Look at its size too: `curl -s -o /dev/null -w '%{time_total} %{size_download}\n' <url>`.
- Compare with the `cab` command that shows the same. If that is much faster, the page does something extra.
- Profile a release build before choosing a fix (`sample <pid>` on macOS, `perf` on Linux). Look for one function called from many places, or many times from one.

## Catching regressions

Timings are too noisy to assert in tests. Assert the work instead, which is the same on every run:

- **Make what should not be read unreadable.** `a_changes_pages_read_no_unrelated_change` breaks an unrelated change's log and loads a change's pages: one that reads it fails.
- **See whether work was redone.** `home_is_read_again_only_once_a_ref_moves` removes what reading home leaves behind, and looks for whether it comes back.
- **Count, then grow.** Count an operation, add more data, and expect the same count. This is how web frameworks catch a query per row. Nothing counts reads here yet; logs read per request would be the count to start with.

Check that such a test fails without the fix.
