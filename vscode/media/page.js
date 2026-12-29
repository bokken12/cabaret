// Shows the pages the extension sends, and sends it what is pressed on them. Runs after the
// script giving pages their keys, whose cursor it carries from one page to the next.
/* global anchor:writable, clearSelection, cursor:writable, extending:writable, leads, lines, moveTo, select, selectable, selected */

const vscode = acquireVsCodeApi();

/** The link to the page shown. */
let shown;
/** How each page was left, by its link: the cursor's row and the closed folds by where they lead. */
const left = new Map();

const folds = () => [...document.querySelectorAll("details:not(.ask)")];
const foldLeads = (fold) => leads(fold.querySelector("summary"));

/** Tell the extension what its commands are to act on. */
function tell() {
  // In the order shown, whatever order they were selected in.
  const rows = [...document.querySelectorAll("[data-row]")].filter((row) => selected.has(row));
  vscode.postMessage({ kind: "cursor", link: leads(cursor), selected: rows.map(leads) });
}

/** Whether replacing the page would lose something being typed. */
function typing() {
  const fields = [...document.querySelectorAll('input:not([type="hidden"]), textarea')];
  return fields.some((field) => field === document.activeElement || field.value !== field.defaultValue);
}

function leave() {
  const closed = folds().filter((fold) => !fold.open);
  left.set(shown, { cursor: leads(cursor), closed: new Set(closed.map(foldLeads)), scroll: window.scrollY });
}

function show({ link, html }) {
  if (shown !== undefined) {
    leave();
  }
  const kept = link === shown ? new Set([...selected].map(leads)) : new Set();
  const from = leads(anchor);
  shown = link;
  vscode.setState({ link });
  document.querySelector("main").outerHTML = html;
  // Its row went with the page before, and this one may have none to move to.
  cursor = undefined;
  const before = left.get(link);
  for (const fold of folds()) {
    fold.open = before?.closed.has(foldLeads(fold)) !== true;
  }
  const rows = lines();
  select([...document.querySelectorAll("[data-row]")].filter((row) => selectable(row) && kept.has(leads(row))));
  anchor = selected.size === 0 ? undefined : rows.find((row) => leads(row) === from);
  extending &&= anchor !== undefined;
  moveTo(
    rows.find((row) => before?.cursor !== undefined && leads(row) === before.cursor) ??
      rows.find((row) => row.matches("[data-cursor]")) ??
      rows[0],
  );
  window.scrollTo(0, before?.scroll ?? 0);
  document.querySelector("[autofocus]")?.focus();
}

window.addEventListener("message", ({ data }) => {
  if (!(data.refreshing && data.link === shown && typing())) {
    show(data);
  }
});

document.addEventListener("cursor", tell);
document.addEventListener("selection", tell);

// As lists do, the platform's modifier adds or removes a row.
document.addEventListener(
  "click",
  (event) => {
    const row = event.target.closest(":is(.stacks, .files) [data-row]");
    if (row === null || event.shiftKey || !(event.metaKey || event.ctrlKey)) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    anchor = row;
    select([...selected.symmetricDifference(new Set([row]))].filter(selectable));
  },
  true,
);

// What is right-clicked is acted on with the selection when part of it, and alone otherwise.
document.addEventListener("contextmenu", (event) => {
  if (selected.size > 0 && !selected.has(event.target.closest("[data-row]"))) {
    clearSelection();
  }
});

// Stopped short of the editor, which would open links itself.
document.addEventListener("click", (event) => {
  const link = event.target.closest("a[href]");
  const button = event.target.closest("[data-command]");
  if (link !== null) {
    event.preventDefault();
    event.stopPropagation();
    vscode.postMessage({ kind: "follow", link: link.getAttribute("href") });
  } else if (button !== null) {
    // Not to fold the row it is on.
    event.preventDefault();
    button.closest("[popover]")?.hidePopover();
    vscode.postMessage({ kind: "command", command: button.dataset.command });
  }
});

document.addEventListener("submit", (event) => {
  event.preventDefault();
  const { target: form, submitter } = event;
  const button = submitter ?? form.querySelector("button");
  vscode.postMessage({
    kind: "submit",
    label: button.ariaLabel ?? button.textContent,
    body: new URLSearchParams(new FormData(form)).toString(),
  });
});

vscode.postMessage({ kind: "ready" });
