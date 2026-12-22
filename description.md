A request to GitHub had no time limit, so a connection that stalled hung the sync that made it, in the background or not, for as long as it stayed open. A request now fails once nothing has arrived for 30 seconds, connecting included. There is no limit on the whole of one, so a long answer that is still arriving is left to finish.

30 seconds is open to comment. GitHub gives up on answering after about 10 itself.

No test, since it would take the 30 seconds: I ran a sign-in against a local server that accepts and never answers, and it failed after 36, curl averaging over a few. `git fetch` and `git push`, which syncing runs beside this, still have no limit.