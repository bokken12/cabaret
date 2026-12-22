// Shows the pages the extension sends, and sends it what is pressed on them. Runs after the
// script giving pages their keys, whose cursor it carries from one page to the next.
/* global cursor, fixed, lines, moveTo, root */

const vscode = acquireVsCodeApi();

/** The link to the page shown. */
let shown;
/** How each page was left, by its link: the cursor's row and the closed folds by where they lead. */
const left = new Map();

const leads = (row) => row?.querySelector("a")?.getAttribute("href") ?? undefined;
const folds = () => [...document.querySelectorAll("details:not(.ask)")];
const foldLeads = (fold) => leads(fold.querySelector("summary"));

/** The changes or files selected, to act on together. */
let selected = new Set();
/** The row a selection runs from when extended. */
let anchor;
/** Whether the selection follows the cursor. */
let extending = false;

/** Rows shown as context are not the section's to act on. */
const selectable = (row) => row.matches(":is(.stacks, .files) .row:not(.context)");

function select(rows) {
  for (const row of selected) {
    row.classList.remove("selected");
  }
  selected = new Set(rows);
  for (const row of selected) {
    row.classList.add("selected");
  }
  const bar = document.querySelector(".selection");
  if (bar !== null) {
    bar.hidden = selected.size === 0;
    bar.querySelector("b").textContent = `${selected.size} selected`;
  }
}

function selectTo(row) {
  const rows = lines();
  const [from, to] = [rows.indexOf(anchor), rows.indexOf(row)].sort((a, b) => a - b);
  select(rows.slice(Math.max(from, 0), to + 1).filter(selectable));
}

function clearSelection() {
  extending = false;
  anchor = undefined;
  select([]);
}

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

document.addEventListener("cursor", () => {
  if (extending) {
    selectTo(cursor);
  }
  tell();
});

// Before the cursor comes to what is pressed, which is not to extend the selection there, and whose
// own button is not to act on a selection it is no part of.
document.addEventListener(
  "pointerdown",
  ({ target, shiftKey }) => {
    extending = false;
    // Only from a cursor the reader can see.
    if (shiftKey && root.classList.contains("keyboard")) {
      anchor ??= cursor;
    }
    const row = target.closest("button")?.closest("[data-row]") ?? null;
    if (row !== null && !selected.has(row)) {
      clearSelection();
    }
  },
  true,
);

// As lists do: shift selects up to a row, and the platform's modifier adds or removes one.
document.addEventListener(
  "click",
  (event) => {
    const row = event.target.closest(":is(.stacks, .files) [data-row]");
    if (row === null || !(event.shiftKey || event.metaKey || event.ctrlKey)) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (event.shiftKey) {
      anchor ??= row;
      selectTo(row);
    } else {
      anchor = row;
      select([...selected.symmetricDifference(new Set([row]))].filter(selectable));
    }
    tell();
  },
  true,
);

// What is right-clicked is acted on with the selection when part of it, and alone otherwise.
document.addEventListener("contextmenu", (event) => {
  if (selected.size > 0 && !selected.has(event.target.closest("[data-row]"))) {
    clearSelection();
    tell();
  }
});

const { Enter: followCursor, Escape: leavePage } = fixed;
fixed.Enter = () => {
  const open = document.querySelector('.selection:not([hidden]) [data-command="cabaret.stepIn"]');
  if (open === null) {
    followCursor();
  } else {
    open.click();
  }
};
fixed.Escape = () => {
  if (selected.size === 0 && !extending) {
    leavePage();
    return;
  }
  clearSelection();
  tell();
};

document.addEventListener("click", ({ target }) => {
  switch (target.closest("[data-selection]")?.dataset.selection) {
    case "extend":
      anchor = cursor;
      extending = true;
      selectTo(cursor);
      tell();
      break;
    case "clear":
      clearSelection();
      tell();
      break;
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
