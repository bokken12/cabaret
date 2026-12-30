import * as assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout } from "node:timers/promises";
import { type Route } from "@cabaret/node";
import * as vscode from "vscode";

import { early, feature } from "./fixture.js";

const active = () => vscode.window.tabGroups.activeTabGroup.activeTab;

/** Every tab by the kind of thing it shows, the active one marked. */
function screen(): string {
  const tabs = vscode.window.tabGroups.all.flatMap((group) => group.tabs);
  const kind = ({ input }: vscode.Tab) =>
    input instanceof vscode.TabInputWebview ? "page" : input instanceof vscode.TabInputTextDiff ? "diff" : "other";
  return tabs.map((tab) => `  ${tab.isActive ? ">" : " "} ${kind(tab)} ${tab.label}\n`).join("");
}

/** The screen after each of `commands`, run one after another. */
async function transcript(commands: string[]): Promise<string> {
  let out = "";
  for (const command of commands) {
    await vscode.commands.executeCommand(command);
    out += `${command}\n${screen()}`;
  }
  return out;
}

const openPage = (route: Route) => vscode.commands.executeCommand("cabaret.openPage", route);

function workspace(): string {
  const folder = vscode.workspace.workspaceFolders?.[0];
  assert.ok(folder, "no workspace folder");
  return folder.uri.fsPath;
}

/** Run git behind VS Code's back, as an agent in a terminal would. */
const git = (...args: string[]) => execFileSync("git", args, { cwd: workspace(), encoding: "utf8", stdio: "pipe" });

/** Step in from the page once its script has said where its cursor is, which leads elsewhere. */
async function stepIn(): Promise<string> {
  const from = active()?.label;
  while (active()?.label === from) {
    await vscode.commands.executeCommand("cabaret.stepIn");
    await setTimeout(20);
  }
  return `cabaret.stepIn\n${screen()}`;
}

// The tests share the fixture of `.vscode-test.mjs`, and run in order.
suite("pages", () => {
  setup(async () => {
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  });

  test("a page's cursor leads to the change it is on", async () => {
    await openPage({ kind: "Home", section: "outbox" });
    assert.equal(screen(), "  > page Home\n");
    assert.equal(await stepIn(), "cabaret.stepIn\n  > page main\n");
    assert.equal(await transcript(["cabaret.stepOut"]), "cabaret.stepOut\n  > page Home\n");
  });

  test("diffs open beside the page they lead back to", async () => {
    await openPage({ kind: "Show", change: feature });
    const actual = [
      await transcript(["cabaret.diff"]),
      await stepIn(),
      await transcript(["cabaret.stepDown", "cabaret.stepOut", "cabaret.stepOut", "cabaret.stepOut"]),
    ].join("");
    assert.equal(
      actual,
      `cabaret.diff
  > page feature
cabaret.stepIn
    page feature
  > diff src/a.txt (feature)
cabaret.stepDown
    page feature
  > diff src/b.txt (feature)
cabaret.stepOut
  > page feature
cabaret.stepOut
  > page feature
cabaret.stepOut
  > page Home
`,
    );
  });

  test("marking file diffs reviewed moves through review back to its page", async () => {
    await openPage({ kind: "Files", view: "review", change: feature });
    const actual = (await stepIn()) + (await transcript(["cabaret.mark", "cabaret.mark"]));
    assert.equal(
      actual,
      `cabaret.stepIn
    page feature
  > diff src/a.txt (feature, unreviewed)
cabaret.mark
    page feature
  > diff src/b.txt (feature, unreviewed)
cabaret.mark
  > page feature
`,
    );
  });

  test("a page in view follows commits made elsewhere", async () => {
    // Emptied by the marks above, so with nothing to step into until there is something new.
    await openPage({ kind: "Files", view: "review", change: feature });
    writeFileSync(join(workspace(), "src/new.txt"), "new\n");
    git("add", "src/new.txt");
    git("commit", "--message=new");
    try {
      assert.equal(await stepIn(), "cabaret.stepIn\n    page feature\n  > diff src/new.txt (feature, unreviewed)\n");
    } finally {
      git("reset", "--hard", "HEAD~1");
    }
  });

  test("a page coming back into view shows what changed while it was hidden", async () => {
    await openPage({ kind: "Files", view: "workspace", change: feature });
    const readme = vscode.Uri.file(join(workspace(), "README.md"));
    await vscode.window.showTextDocument(readme, { preview: false });
    const file = join(workspace(), "src/a.txt");
    writeFileSync(file, "a, edited\n");
    try {
      await vscode.commands.executeCommand("workbench.action.openEditorAtIndex1");
      while (active()?.label !== "feature") {
        await setTimeout(20);
      }
      const stepped = await stepIn();
      assert.match(stepped, /> diff src\/a\.txt \(feature, uncommitted\)/);
      // What was saved as it opened, whatever is saved after.
      writeFileSync(file, "a, edited again\n");
      const input = active()?.input;
      assert.ok(input instanceof vscode.TabInputTextDiff);
      assert.equal((await vscode.workspace.openTextDocument(input.modified)).getText(), "a, edited\n");
    } finally {
      writeFileSync(file, "a\n");
    }
  });

  test("a landed change opens as it landed, down to the files that land brought", async () => {
    const land = git("rev-parse", "main").trim();
    await openPage({ kind: "Files", view: "diff", change: early, land });
    const actual =
      (await stepIn()) +
      (await transcript(["cabaret.stepDown", "cabaret.stepOut", "cabaret.stepOut", "cabaret.stepOut"]));
    assert.equal(
      actual,
      `cabaret.stepIn
    page early as landed
  > diff early.txt (early, as landed)
cabaret.stepDown
    page early as landed
  > diff notes/early.md (early, as landed)
cabaret.stepOut
  > page early as landed
cabaret.stepOut
  > page early as landed
cabaret.stepOut
  > page early
`,
    );
  });

  test("viewing as someone else writes nothing", async () => {
    const log = () => git("rev-parse", `refs/cabaret/changes/${feature}`);
    await openPage({ kind: "Show", change: feature });
    const before = log();
    await vscode.commands.executeCommand("cabaret.viewAs", "bob@example.com");
    try {
      await vscode.commands.executeCommand("cabaret.toggleEndorsed");
      assert.equal(log(), before);
    } finally {
      // You come first in the picker, which takes a while to show.
      let picked = false;
      const picking = vscode.commands.executeCommand("cabaret.viewAs").then(() => (picked = true));
      while (!picked) {
        await vscode.commands.executeCommand("workbench.action.acceptSelectedQuickOpenItem");
        await setTimeout(20);
      }
      await picking;
    }
  });

  test("saving an unchanged description succeeds", async () => {
    const description = vscode.Uri.from({ scheme: "cabaret-description", path: `/${feature}.md` });
    const save = (text: string) => vscode.workspace.fs.writeFile(description, Buffer.from(text));
    await save("Described.\n");
    await save("Described.\n");
    await save("");
    await save("");
  });

  test("a file right-clicked on the review page is marked where the cursor is", async () => {
    const lastAction = () => git("log", "-1", "--format=%B", `refs/cabaret/changes/${feature}`);
    writeFileSync(join(workspace(), "src/c.txt"), "c\n");
    await openPage({ kind: "Files", view: "workspace", change: feature });
    await vscode.commands.executeCommand("cabaret.commitAll");
    await openPage({ kind: "Files", view: "review", change: feature });
    // Until the page's script has said where its cursor is, there is no file to mark.
    while (!lastAction().includes("src/c.txt")) {
      await vscode.commands.executeCommand("cabaret.mark", { webviewSection: "unreviewed" });
      await setTimeout(20);
    }
    assert.match(lastAction(), /"action":"mark".*"file":"src\/c\.txt"/);
  });

  test("a command acts on the change its page is about", async () => {
    const lastAction = () => git("log", "-1", "--format=%B", `refs/cabaret/changes/${feature}`);
    await openPage({ kind: "Show", change: feature });
    await vscode.commands.executeCommand("cabaret.widenReviewing");
    assert.match(lastAction(), /"action":"set-reviewing","reviewing":"owners"/);
    // Everything is marked by now, so no safeguard asks first.
    await vscode.commands.executeCommand("cabaret.toggleEndorsed");
    assert.match(lastAction(), /"action":"endorse"/);
    await vscode.commands.executeCommand("cabaret.toggleEndorsed");
    assert.match(lastAction(), /"action":"unendorse"/);
  });

  test("a page without rows has no cursor to step in from", async () => {
    // Nothing reports the page's script having shown each page.
    const shown = () => setTimeout(500);
    await openPage({ kind: "Home", section: "outbox" });
    await shown();
    await openPage({ kind: "Files", view: "review", change: feature });
    await shown();
    assert.equal(await transcript(["cabaret.stepIn"]), "cabaret.stepIn\n  > page feature\n");
  });
});
