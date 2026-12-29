`minimum-owners` was read from the change's own tip alone, so a change could edit `.cabaret/config.toml` to need fewer owners than the branch it landed in asked for, and land by its own rule.

A change now needs as many owners as its own config asks for or any of its parents' does, whichever is more. It can raise the number it lands under and not lower it. Lowering it for a repository so takes a change with as many owners as the repository asked for until then. Parents are read at their present tips, so raising the number on a trunk applies to the open changes on it at once.

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
