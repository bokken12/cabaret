Drop unimplemented CLI commands

Removes change owners show, change parents show, change parents set and change todo, which only failed as not implemented, and change parents create, which change create --child does too. Unlike change create --child, parents create took the current change by default but accepted no --allow, so it could not override create_parent's unfixed-parents safeguard.