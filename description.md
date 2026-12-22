Text pages in VS Code named a change's parents, the parents it is behind, and the changes in a next step by id. They now give the title, quoted as in the editor's messages. `cab` still prints ids.

`Text` is drawn by id as before, and `page_text`, which only the editor calls, then swaps in the title wherever a piece of text is an id leading to that change. So there is no second way of drawing pages, at the cost of one short query per change named.

To look at:

- A page still shows its own change's id on its `Id:` line, and "Landed:" still lists the id before the title.
- Each parent in "behind ..." now leads to that parent, in the editor and in how `cab` styles nothing, so its output is unchanged.