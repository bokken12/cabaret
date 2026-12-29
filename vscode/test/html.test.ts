import * as assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { setTimeout } from "node:timers/promises";
import * as vscode from "vscode";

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

const openPage = (uri: string) => vscode.commands.executeCommand("cabaret.openPage", uri);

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
suite("html pages", () => {
  setup(async () => {
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  });

  test("a page's cursor leads to the change it is on", async () => {
    await openPage("cabaret:/home/outbox");
    assert.equal(screen(), "  > page Home\n");
    assert.equal(await stepIn(), "cabaret.stepIn\n  > page main\n");
    assert.equal(await transcript(["cabaret.stepOut"]), "cabaret.stepOut\n  > page Home\n");
  });

  test("diffs open beside the page they lead back to", async () => {
    await openPage("cabaret:/show/feature");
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
    await openPage("cabaret:/review/feature");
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

  test("a file right-clicked on the review page is marked where the cursor is", async () => {
    const workspace = vscode.workspace.workspaceFolders?.[0]?.uri;
    assert.ok(workspace);
    const lastAction = () =>
      execFileSync("git", ["log", "-1", "--format=%B", "refs/cabaret/changes/feature"], {
        cwd: workspace.fsPath,
        encoding: "utf8",
      });
    await vscode.workspace.fs.writeFile(vscode.Uri.joinPath(workspace, "src/c.txt"), Buffer.from("c\n"));
    await openPage("cabaret:/workspace/feature");
    await vscode.commands.executeCommand("cabaret.commitAll");
    await openPage("cabaret:/review/feature");
    // Until the page's script has said where its cursor is, there is no file to mark.
    while (!lastAction().includes("src/c.txt")) {
      await vscode.commands.executeCommand("cabaret.mark", { webviewSection: "unreviewed" });
      await setTimeout(20);
    }
    assert.match(lastAction(), /"action":"mark".*"file":"src\/c\.txt"/);
  });

  test("a page without rows has no cursor to step in from", async () => {
    // Nothing reports the page's script having shown each page.
    const shown = () => setTimeout(500);
    await openPage("cabaret:/home/outbox");
    await shown();
    await openPage("cabaret:/review/feature");
    await shown();
    assert.equal(await transcript(["cabaret.stepIn"]), "cabaret.stepIn\n  > page feature\n");
  });
});
