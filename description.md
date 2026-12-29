Sync used to delete the branch of every change archived for 30 days and move its log into origin's archive. By default it now deletes nothing. A repository asks for it in `.cabaret/config.toml`:

    delete-archived-after-days = 30   # or "never", the default

Each change goes by the config at its own tip rather than the trunk's, so a new setting applies to the changes that have it and not to those archived before. A change whose config cannot be read is kept, so that one bad archived branch does not stop every sync.

`quiet-days` is gone. It also took unread review of a landed change off home after 30 days, which hid work nobody had done. Such review now stays on home until it is made, or until the change's log goes to origin's archive.

A Cabaret from before this refuses a config with the new setting, and goes on deleting after 30 days. This one refuses a config that still has `quiet-days`.

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
