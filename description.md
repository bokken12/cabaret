A setting in `.cabaret/config.toml` that a Cabaret did not know made the whole file unreadable to it. With one on the trunk, home failed outright, so the first new setting to land would have taken home from everyone on an older Cabaret.

Such settings are now ignored, and the foot of home names them while the trunk has any, since one may be misspelt.

A misspelt setting is named only once it has landed, not on the change that adds it. A value that cannot be read, such as `minimum-owners = 0`, still fails as before; the change on top of this one deals with that.