The `CR`s and `XCR`s asking you within the change checked out in the window are listed in Problems, where `F8` steps through them. `Cabaret: Show CRs`, `SPC a f c r` with leaderkey, brings them up to date and into view.

- They are read from what is saved, committed or not, on save, when refs move and when the window regains focus. `cab change crs` still reads the change's tip.
- They are of Information severity, so they neither look like build failures nor color files in the explorer.
- `CR-soon`, `CR-someday` and those asking others are left out.

Unlike syncing, this starts with the window rather than with the first page opened.

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
