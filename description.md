Outbound approval. With forge export on, syncing approves the forge change of each change you endorse, as the account your token authenticates, unless that account opened it or the forge already has it approving.

The forge's word on your account counts as yours. When a forge change has since said the account does not approve (its approval was dismissed, or it asked for changes), syncing takes your endorsement back, whether or not export is on, so the two agree; endorsing again approves again. An endorsement stands against the forge only when made knowing what the forge said, which `Metadata::forge_endorsement` reads from the log's ancestry.

Syncing now asks GitHub once whose token it holds. `GitHub::find` also returns the pull request's author.
