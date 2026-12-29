A change used to need two owners before it opened to every reviewer or landed, unless `.cabaret/config.toml` said otherwise. It now needs one, and a repository that wants a second person on every change asks for it:

    minimum-owners = 2

So by default a lone owner's endorsement, once they have reviewed every file, puts the change up for review by all.

Tests no longer set `minimum-owners = 1`, and those about having too few owners ask for two.

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
