Sync used to delete the branch of every change archived for 30 days and move its log into origin's archive. By default it now deletes nothing. A repository asks for it in `.cabaret/config.toml`:

    delete-archived-after-days = 30   # or "never", the default

Each change goes by the config at its own tip rather than the trunk's, so a new setting applies to the changes that have it and not to those archived before. A change whose config cannot be read is kept, so that one bad archived branch does not stop every sync.

`quiet-days` still says how long unread review of a landed change stays on home, from the trunk's config, and no longer has a part in deletion.

A Cabaret from before this refuses a config with the new setting, and goes on deleting after 30 days.

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
