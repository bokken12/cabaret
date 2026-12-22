The server's content security policy said only who may frame a page. Pages have no inline script or style and load `/style.css` and `/keys.js` alone, so it now also refuses anything the server does not itself serve. That is a second line of defence, should text from a repository ever get past escaping.

`form-action` is left out on purpose: signing out redirects to GitHub, and Chrome holds that policy to a form's redirects too.

joel: if it ain't broke, don't fix it