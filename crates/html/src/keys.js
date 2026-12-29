// Keyboard navigation over a page. The page says what each key does, as `data-key` on the element
// it acts on; this only moves a cursor over the lines and presses them.

const lines = () => [...document.querySelectorAll("[data-row]")].filter((line) => line.checkVisibility());

// Where the cursor was left on this page, kept by the row's link, or else its place among the rows,
// as an action may have taken the row away.
const PLACE = `cursor:${location.pathname}${location.search}`;
const titled = (line) => line?.querySelector("a.title")?.getAttribute("href");

function leftAt() {
  const { link, at } = JSON.parse(sessionStorage.getItem(PLACE)) ?? { at: -1 };
  const shown = lines();
  return shown.find((line) => link !== undefined && titled(line) === link) ?? shown[Math.min(at, shown.length - 1)];
}

window.addEventListener("pagehide", () => {
  sessionStorage.setItem(PLACE, JSON.stringify({ link: titled(cursor), at: lines().indexOf(cursor) }));
});

let cursor = leftAt() ?? document.querySelector("[data-row][data-cursor]") ?? lines()[0];
let pending = "";
let pendingSince = 0;

// How long a chord waits for its next key, in milliseconds.
const CHORD = 2000;

// The cursor shows once a key has been pressed, so that whoever points instead is not left to
// wonder at it, and stays shown on the pages after.
const root = document.documentElement;
root.classList.toggle("keyboard", sessionStorage.getItem("keyboard") !== null);

function showCursor() {
  root.classList.add("keyboard");
  sessionStorage.setItem("keyboard", "");
}

function moveTo(line) {
  if (line === undefined) {
    return;
  }
  cursor?.classList.remove("cursor");
  cursor = line;
  cursor.classList.add("cursor");
  cursor.scrollIntoView({ block: "nearest" });
  cursor.dispatchEvent(new Event("cursor", { bubbles: true }));
}

function step(by) {
  const shown = lines();
  const at = shown.indexOf(cursor);
  moveTo(shown[Math.min(Math.max(at + by, 0), shown.length - 1)]);
}

// The element `key` acts on: the cursor line's own, else the only one on the page, else one in the
// unseen menu.
function bound(key) {
  const all = [...document.querySelectorAll("[data-key]")].filter((element) => element.dataset.key === key);
  const seen = all.filter((element) => element.closest("menu") === null);
  const [only, ...others] = seen.length === 0 ? all : seen;
  return seen.find((element) => cursor?.contains(element)) ?? (others.length === 0 ? only : undefined);
}

function press(element) {
  if (element.matches("input, textarea, select")) {
    for (let fold = element.closest("details"); fold !== null; fold = fold.parentElement.closest("details")) {
      fold.open = true;
    }
    element.focus();
    if (!element.matches("select")) {
      element.select();
    }
  } else {
    element.click();
  }
}

// A dialog over the page, gone once closed.
function openDialog(name) {
  const dialog = document.createElement("dialog");
  dialog.className = name;
  document.body.appendChild(dialog);
  dialog.addEventListener("close", () => dialog.remove());
  dialog.showModal();
  return dialog;
}

function help() {
  const dialog = openDialog("keys");
  const fixed = [
    ["j / k, ↓ / ↑", "move down / up"],
    ["gg / G", "move to the top / bottom"],
    ["enter", "open what the line leads to"],
    ["tab", "fold or unfold the line"],
    ["escape", "step out to the page above"],
    ["R", "reload"],
    ["?", "show these keys"],
  ];
  // The menu's first, as it says in full what a button may say in the light of what is beside it.
  const keyed = ["menu [data-key]", "[data-key]"].flatMap((each) => [...document.querySelectorAll(each)]);
  const offered = keyed.map((element) => [
    element.dataset.key,
    element.ariaLabel ?? (element.closest("form")?.querySelector("button") ?? element).textContent.trim(),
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
}

// Move to the line leading to `url`, or go there when none does.
function goTo(url) {
  const line = lines().find((each) => each.querySelector("a.title")?.href === url);
  if (line === undefined) {
    location.assign(url);
  } else {
    moveTo(line);
  }
}

// This page, as forms name where to lead back to.
const here = () => location.pathname + location.search;

// Show the page `link` leads to over this one, or go there if it cannot be had.
async function openOver(link) {
  const dialog = openDialog("over");
  dialog.ariaLabel = link.ariaLabel ?? link.textContent;
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog || event.target.closest('a[rel="up"]') !== null) {
      event.preventDefault();
      dialog.close();
    } else if (event.target.matches("a.choice")) {
      event.preventDefault();
      dialog.close();
      goTo(event.target.href);
    }
  });
  try {
    const response = await fetch(link.href);
    if (!response.ok) {
      throw new Error(response.statusText);
    }
    if (response.redirected) {
      dialog.close();
      goTo(response.url);
      return;
    }
    const page = new DOMParser().parseFromString(await response.text(), "text/html");
    dialog.replaceChildren(page.querySelector("main"));
    for (const back of dialog.querySelectorAll('form[action="/act"] [name="back"]')) {
      back.value = here();
    }
    dialog.querySelector('[autofocus], input:not([type="hidden"])')?.focus();
  } catch {
    if (dialog.open) {
      location.assign(link.href);
    }
  }
}

// Say `text` over the page, as the page after an action says what it did.
function say(text) {
  document.querySelector(".notice")?.remove();
  const notice = document.createElement("p");
  notice.className = "notice";
  notice.role = "status";
  notice.textContent = text;
  document.querySelector("main").before(notice);
}

let pressing = false;

// Press what `button`'s key presses on the page of the change this one is about, or of the one the
// cursor is on, coming back here after.
async function pressOnChange(button) {
  const { key } = button.dataset;
  const page = button.closest("menu").dataset.changePage ?? cursor?.querySelector("a.title")?.href;
  if (page === undefined || pressing) {
    return;
  }
  pressing = true;
  try {
    const response = await fetch(page);
    if (!response.ok) {
      throw new Error(response.statusText);
    }
    const there = new DOMParser().parseFromString(await response.text(), "text/html");
    const element = there.querySelector(`[data-key="${key}"]`);
    if (element === null) {
      say(`${button.textContent}: not something to do here now`);
    } else if (element.matches("[data-over]")) {
      await openOver(element);
    } else if (element.matches("a")) {
      location.assign(element.href);
    } else {
      const form = element.closest("form");
      form.elements.back.value = here();
      if (element.matches("button")) {
        form.hidden = true;
        document.body.appendChild(form);
        form.requestSubmit(element);
        form.remove();
      } else {
        const dialog = openDialog("over");
        dialog.ariaLabel = button.textContent;
        dialog.appendChild(document.createElement("main")).appendChild(form);
        element.focus();
      }
    }
  } catch {
    location.assign(page);
  } finally {
    pressing = false;
  }
}

function stepOut() {
  document.querySelector('a[rel="up"]')?.click();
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
  if (
    event.ctrlKey ||
    event.metaKey ||
    event.altKey ||
    document.querySelector("dialog[open], :popover-open") !== null
  ) {
    return;
  }
  if (event.target.matches("input, textarea, select")) {
    if (event.key === "Escape") {
      event.target.blur();
    } else if (event.key === "Enter" && event.shiftKey) {
      event.preventDefault();
      event.target.form?.requestSubmit();
    }
    return;
  }
  // A control under focus takes its own keys: enter submits the form the reader tabbed through.
  if (["Enter", " "].includes(event.key) && event.target.matches("button, a, summary:not([data-row])")) {
    return;
  }
  if (event.key === "Shift") {
    return;
  }
  if (event.timeStamp - pendingSince > CHORD) {
    pending = "";
  }
  pendingSince = event.timeStamp;
  showCursor();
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

// A fold closed by the mouse may hide the cursor, which then rests on what closed over it.
document.addEventListener(
  "toggle",
  (event) => {
    if (cursor?.checkVisibility() === false) {
      moveTo(event.target.querySelector("summary[data-row]"));
    }
  },
  true,
);

moveTo(cursor);

// What is pressed on a row acts where the cursor is.
document.addEventListener("pointerdown", (event) => moveTo(event.target.closest("[data-row]") ?? undefined));

// Double-clicking what can be edited opens it to edit, as the link beside it does.
document.addEventListener("dblclick", (event) => {
  event.target.closest("[data-row]")?.querySelector("a.edit")?.click();
});

document.addEventListener("click", (event) => {
  if (event.target.matches("[data-says]")) {
    say(event.target.textContent);
    return;
  }
  if (event.target.matches("[data-on-change]")) {
    void pressOnChange(event.target);
    return;
  }
  const link = event.target.closest("a[data-over]");
  if (link !== null && !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey) {
    event.preventDefault();
    openOver(link);
  }
});

// A picker's field narrows the choices below it to those holding what is typed. Enter takes the
// one picked out, or what is typed when it matches none.
const choices = (picker) => [...picker.querySelectorAll(".choice:not([hidden])")];

function pick(picker, choice) {
  picker.querySelector(".picked")?.classList.remove("picked");
  choice?.classList.add("picked");
  choice?.scrollIntoView({ block: "nearest" });
}

document.addEventListener("input", (event) => {
  const picker = event.target.closest(".picker");
  if (picker === null) {
    return;
  }
  const typed = event.target.value.trim().toLowerCase();
  for (const choice of picker.querySelectorAll(".choice")) {
    choice.hidden = !`${choice.value ?? ""} ${choice.textContent}`.toLowerCase().includes(typed);
  }
  pick(picker, typed === "" ? undefined : choices(picker)[0]);
});

document.addEventListener("keydown", (event) => {
  const picker = event.target.closest(".picker");
  if (picker === null || !event.target.matches("input") || event.isComposing) {
    return;
  }
  const shown = choices(picker);
  const at = shown.findIndex((choice) => choice.matches(".picked"));
  if (event.key === "ArrowDown") {
    pick(picker, shown[Math.min(at + 1, shown.length - 1)]);
  } else if (event.key === "ArrowUp") {
    pick(picker, shown[Math.max(at - 1, 0)]);
  } else if (event.key === "Enter" && !event.shiftKey && at !== -1) {
    shown[at].click();
  } else {
    return;
  }
  event.preventDefault();
});
