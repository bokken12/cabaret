The editor draws pages only as HTML, so its text buffers go, with the `cab config pages` setting that chose between them. The manifest now binds keys only on file diffs, as pages have theirs from `keys.js`; vim's own motions and search no longer reach pages.

What the text suite tested beyond text pages is now tested through HTML ones: CRs, descriptions, landed changes, viewing as someone else, and pages refreshing.

`Text` in `cabaret-page` still draws tabs, targets and folds that only the editor used.