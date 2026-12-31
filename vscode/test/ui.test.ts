import * as assert from "node:assert/strict";
import { setTimeout } from "node:timers/promises";
import * as vscode from "vscode";

suite("UI", () => {
  const labels = () => vscode.window.tabGroups.all.flatMap(({ tabs }) => tabs.map(({ label }) => label));

  /** Waits for `command`'s page to be the only tab, called `title`, as only the UI itself says. */
  async function shows(command: string, title: string): Promise<void> {
    await vscode.commands.executeCommand(command);
    const deadline = Date.now() + 15_000;
    while (labels().join() !== title && Date.now() < deadline) {
      await setTimeout(50);
    }
    assert.deepEqual(labels(), [title]);
  }

  teardown(() => vscode.commands.executeCommand("workbench.action.closeAllEditors"));

  test("each command shows its page in the one tab", async () => {
    await shows("cabaret.showChange", "feature");
    await shows("cabaret.home", "Cabaret");
    await shows("cabaret.workspaceDiff", "feature");
  });
});
