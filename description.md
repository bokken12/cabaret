extension.ts held everything in one file, and its commands reached into text editors for what to act on. It is now a module per concern, and commands ask an `ActivePage` what it is about, what is selected and where its cursor leads. Pages in a text editor (`textPages.ts`) are one implementation; `Pages` leaves room for another.

No behaviour changes.

The integration tests had 4 failures on main: their fixture landed a change with one owner, which the `few-owners` safeguard has come to refuse, and nothing looked at the refusal. The fixture now allows it, and fails on any refusal it does not expect.