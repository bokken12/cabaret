Types for review obligations, with no reading from git and nothing using them yet.

A role's file lists its members one to a line, each an email or another role, among blank lines and # comments; Roles::resolve follows roles through to people and refuses a role that includes itself or names one that does not exist.

An obligations file is TOML: inherit (true unless set) and [[rule]] entries of files, block and follow. A rule's files are pathspecs matched from the file's directory, with * staying within a directory and ** crossing them. block and follow parse to a Demand: alternatives separated by |, each of parts joined by &, each part an email, a role, or N of a role, with no parentheses. Demand::asked says whose review would still count, given who has reviewed, and None once it is met.