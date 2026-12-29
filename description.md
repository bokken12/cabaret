Every load of home worked it out afresh from every change, taking 1.1 seconds on a repository of 1,374 open ones even when nothing had happened since the last.

Now a `Cabaret` keeps each viewer's sections along with where the refs pointed, and reads home again only once one has moved, or the day has changed. A load with nothing moved takes 55 milliseconds, nearly all of it listing refs. The first after one moves still takes 1.1 seconds.

Only pages for people elsewhere are kept, as the server's are: home on one's own device also shows what is uncommitted in workspaces, which no ref tells.
