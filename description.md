A `//` in a string, as in a test writing a file with a `CR`, was taken for a comment, as was any language's opener in any file. A file's suffix now says what opens its comments and strings; files of other suffixes are searched as before, for any opener.

A `CR` also has to be followed by `:`, `(`, `-soon` or `-someday` wherever it is, so `// CR unmarked` is no longer one. In Markdown only `<!--`, a bullet or the start of an unindented line will do, so examples in code blocks do not count.

Lines are still read alone, so one within a string of several lines that looks like a comment is found. Following strings across lines could lose its place and miss a `CR` that should block.