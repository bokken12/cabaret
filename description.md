Every change ever made keeps a log ref on origin, which every fetch lists. This change teaches Cabaret to read logs from one shared ref, `refs/cabaret/archive`. The next change moves logs there.

The archive's tree finds a log head by change id. Its commits have the log heads as parents, so origin keeps each log and everything needed to read it.

- A change whose log is only in the archive still opens by its id and shows among the lands on its parent's page. Home and the list of changes leave it out, so they cost nothing for it.
- Its name is still taken: creating a change under it is refused.
- A write to it, such as a late review, gives the log a ref of its own again, continuing from the archived head.

Only origin's archive is read, as last fetched. No device keeps one of its own, so there are never two to merge.
