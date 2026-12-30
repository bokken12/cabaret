The editor's commands reimplemented what `Action::perform` does, with wording of their own. They now perform an `ActionKind` through one add-on method, which replaces 16.

- Refusals carry the command they refused, so dialogs read alike everywhere: "Remove parent of “x” anyway?"
- Declining a refusal reports "stopped before “x”" for sequences, and nothing for other commands.
- Editing a title now notifies, as on the web.
- The test fixture's changes have generated ids, passed to the tests by environment.