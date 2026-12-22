Closing a pull request archives its change, and opening another from the same branch left it archived: it was on nobody's home while its pull request was open. Only reopening the same pull request unarchived.

The event that opens a pull request now unarchives too. Events a log already holds are not rewritten, so a change already stuck this way is unarchived by hand.

An older Cabaret writes the opening event differently, which is why this is on "A forge event recorded twice folds once". Also, importing for the first time an open pull request whose change was archived in Cabaret before it was opened now opens the change.