// Keyboard navigation over a page the server rendered. The server says what each key does, as
// `data-key` on the element it acts on; this only moves a cursor over the lines and presses them.

const lines = () => [...document.querySelectorAll(".page .line")].filter((line) => line.checkVisibility());

let cursor = document.querySelector(".page .line[data-cursor]") ?? lines()[0];
let pending = "";
let pendingSince = 0;

// How long a chord waits for its next key, in milliseconds.
const CHORD = 2000;

function moveTo(line) {
  if (line === undefined) {
    return;
  }
  cursor?.classList.remove("cursor");
  cursor = line;
  cursor.classList.add("cursor");
  cursor.scrollIntoView({ block: "nearest" });
}

function step(by) {
  const shown = lines();
  const at = shown.indexOf(cursor);
  moveTo(shown[Math.min(Math.max(at + by, 0), shown.length - 1)]);
}

// The element `key` acts on: the cursor line's own, else the only one on the page.
function bound(key) {
  const all = [...document.querySelectorAll("[data-key]")].filter((element) => element.dataset.key === key);
  return all.find((element) => cursor?.contains(element)) ?? (all.length === 1 ? all[0] : undefined);
}

function press(element) {
  if (element.matches("input, textarea")) {
    for (let fold = element.closest("details"); fold !== null; fold = fold.parentElement.closest("details")) {
      fold.open = true;
    }
    element.focus();
    element.select();
  } else {
    element.click();
  }
}

function help() {
  let dialog = document.querySelector("dialog.keys");
  if (dialog === null) {
    dialog = document.createElement("dialog");
    dialog.className = "keys";
    const fixed = [
      ["j / k, ↓ / ↑", "move down / up"],
      ["gg / G", "move to the top / bottom"],
      ["enter", "open what the line leads to"],
      ["tab", "fold or unfold the line"],
      ["escape", "step out to the page above"],
      ["R", "reload"],
      ["?", "show these keys"],
    ];
    const offered = [...document.querySelectorAll("[data-key]")].map((element) => [
      element.dataset.key,
      (element.closest("form")?.querySelector("button") ?? element).textContent.trim().replace(/^\[.\] /, ""),
    ]);
    const seen = new Set();
    for (const [key, does] of [...fixed, ...offered]) {
      if (seen.has(key)) {
        continue;
      }
      seen.add(key);
      const row = dialog.appendChild(document.createElement("div"));
      row.appendChild(document.createElement("kbd")).textContent = key;
      row.append(` ${does}`);
    }
    document.body.appendChild(dialog);
  }
  dialog.showModal();
}

function stepOut() {
  const up = document.querySelector('link[rel="up"]');
  if (up !== null) {
    location.assign(up.href);
  }
}

const fixed = {
  j: () => step(1),
  k: () => step(-1),
  ArrowDown: () => step(1),
  ArrowUp: () => step(-1),
  gg: () => moveTo(lines()[0]),
  G: () => moveTo(lines().at(-1)),
  Enter: () => cursor?.querySelector("a")?.click(),
  Escape: stepOut,
  R: () => location.reload(),
  "?": help,
};

document.addEventListener("keydown", (event) => {
  if (event.ctrlKey || event.metaKey || event.altKey || document.querySelector("dialog[open]") !== null) {
    return;
  }
  if (event.target.matches("input, textarea")) {
    if (event.key === "Escape") {
      event.target.blur();
    } else if (event.key === "Enter" && event.shiftKey) {
      event.preventDefault();
      event.target.form.requestSubmit();
    }
    return;
  }
  // A control under focus takes its own keys: enter submits the form the reader tabbed through.
  if (["Enter", " "].includes(event.key) && event.target.matches("button, a, summary:not(.line)")) {
    return;
  }
  if (event.key === "Shift") {
    return;
  }
  if (event.timeStamp - pendingSince > CHORD) {
    pending = "";
  }
  pendingSince = event.timeStamp;
  if (event.key === "Tab" && !event.shiftKey && cursor?.matches("summary")) {
    pending = "";
    cursor.parentElement.open = !cursor.parentElement.open;
    event.preventDefault();
    return;
  }
  pending += event.key;
  const keys = [
    ...Object.keys(fixed),
    ...[...document.querySelectorAll("[data-key]")].map((element) => element.dataset.key),
  ];
  if (!keys.some((key) => key.startsWith(pending))) {
    pending = "";
    return;
  }
  if (!keys.includes(pending)) {
    return;
  }
  const key = pending;
  pending = "";
  event.preventDefault();
  const element = bound(key);
  if (element !== undefined) {
    press(element);
  } else {
    fixed[key]?.();
  }
});

// A fold opens and closes from its arrow alone: its line reaches across the page, and a click
// on the rest of it is not one on the fold.
document.addEventListener("click", (event) => {
  const summary = event.target.closest("summary.line");
  if (summary === null || event.target.closest("a, button, input, textarea") !== null) {
    return;
  }
  const contents = document.createRange();
  contents.selectNodeContents(summary);
  if (event.clientX >= contents.getBoundingClientRect().left) {
    event.preventDefault();
  }
});

// A fold closed by the mouse may hide the cursor, which then rests on what closed over it.
document.addEventListener(
  "toggle",
  (event) => {
    if (cursor?.checkVisibility() === false) {
      moveTo(event.target.querySelector("summary.line"));
    }
  },
  true,
);

moveTo(cursor);

// Double-clicking what can be edited opens it to edit, as the link beside it does.
document.addEventListener("dblclick", (event) => {
  const line = event.target.closest(".line");
  const edit = line?.querySelector("a.edit") ?? (line?.matches(".prose") ? bound("!d") : undefined);
  edit?.click();
});
