import * as assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout } from "node:timers/promises";
import { type PlacedCr } from "@cabaret/node";
import * as vscode from "vscode";

import { crStyle, Inheritance } from "../src/crStyles.js";

/** Every tab, the active one marked, then the cursor's line in the active editor. */
function screen(): string {
  const tabs = vscode.window.tabGroups.all.flatMap((group) => group.tabs);
  const lines = tabs.map((tab) => `${tab.isActive ? ">" : " "} ${tab.label}`);
  const editor = vscode.window.activeTextEditor;
  if (editor !== undefined) {
    const { uri } = editor.document;
    const { line } = editor.selection.active;
    // Without the query, which holds revisions that differ from run to run.
    lines.push(`${uri.scheme}:${uri.path}:${line}: ${editor.document.lineAt(line).text}`.trimEnd());
  }
  return lines.map((line) => `  ${line}\n`).join("");
}

/** Put the cursor on the active editor's first occurrence of `text`. */
function cursorTo(text: string): void {
  const editor = vscode.window.activeTextEditor;
  assert.ok(editor, "no active editor");
  const lines = editor.document.getText().split("\n");
  const line = lines.findIndex((candidate) => candidate.includes(text));
  const found = lines[line];
  assert.ok(found !== undefined, `no line contains ${JSON.stringify(text)} in\n${lines.join("\n")}`);
  const position = new vscode.Position(line, found.indexOf(text));
  editor.selection = new vscode.Selection(position, position);
}

/**
 * Commands run one after another, each with the cursor first moved onto some text, and the screen
 * after each, so a whole workflow is compared at once.
 */
async function transcript(steps: [command: string, at?: string][]): Promise<string> {
  let out = "";
  for (const [command, at] of steps) {
    if (at !== undefined) {
      cursorTo(at);
    }
    await vscode.commands.executeCommand(command);
    out += `${command}${at === undefined ? "" : ` at ${JSON.stringify(at)}`}\n${screen()}`;
  }
  return out;
}

// The tests share the fixture of `.vscode-test.mjs`, and run in order.
suite("text pages", () => {
  setup(async () => {
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  });

  test("moving between pages and file diffs replaces a single tab", async () => {
    const actual = await transcript([
      ["cabaret.home"],
      ["cabaret.stepIn", "outbox"],
      ["cabaret.stepIn", "feature"],
      ["cabaret.diff"],
      ["cabaret.stepIn", "a.txt"],
      ["cabaret.stepDown"],
      ["cabaret.stepOut"],
      ["cabaret.stepOut"],
      ["cabaret.stepOut"],
    ]);
    assert.equal(
      actual,
      `cabaret.home
  > inbox
  cabaret:/home/inbox:0:  ╭─────────┬──────────┬──────────────╮
cabaret.stepIn at "outbox"
  > outbox
  cabaret:/home/outbox:0:  ╭─────────┬──────────┬──────────────╮
cabaret.stepIn at "feature"
  > feature
  cabaret:/show/feature:0: feature
cabaret.diff
  > feature
  cabaret:/diff/feature:6: ├─○ a.txt +1
cabaret.stepIn at "a.txt"
  > src/a.txt (feature)
  cabaret-blob:/src/a.txt:0: a
cabaret.stepDown
  > src/b.txt (feature)
  cabaret-blob:/src/b.txt:0: b
cabaret.stepOut
  > feature
  cabaret:/diff/feature:6: ├─○ a.txt +1
cabaret.stepOut
  > feature
  cabaret:/show/feature:0: feature
cabaret.stepOut
  > inbox
  cabaret:/home/inbox:1:  │ inbox 1 │ outbox 1 │ workspaces 1 │
`,
    );
  });

  test("marking file diffs reviewed moves through review to its emptied page", async () => {
    const actual = await transcript([
      ["cabaret.home"],
      ["cabaret.stepIn", "outbox"],
      ["cabaret.stepIn", "feature"],
      ["cabaret.review"],
      ["cabaret.stepIn", "a.txt"],
      ["cabaret.mark"],
      ["cabaret.mark"],
    ]);
    assert.equal(
      actual,
      `cabaret.home
  > inbox
  cabaret:/home/inbox:1:  │ inbox 1 │ outbox 1 │ workspaces 1 │
cabaret.stepIn at "outbox"
  > outbox
  cabaret:/home/outbox:5: ╰─○   feature  request review
cabaret.stepIn at "feature"
  > feature
  cabaret:/show/feature:0: feature
cabaret.review
  > feature
  cabaret:/review/feature:6: ├─○ a.txt +1
cabaret.stepIn at "a.txt"
  > src/a.txt (feature, unreviewed)
  cabaret-blob:/src/a.txt:0: a
cabaret.mark
  > src/b.txt (feature, unreviewed)
  cabaret-blob:/src/b.txt:0: b
cabaret.mark
  > feature
  cabaret:/review/feature:6:
`,
    );
  });

  test("workspace file diffs show what was saved as they opened", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder, "no workspace folder");
    const file = join(folder.uri.fsPath, "src/a.txt");
    writeFileSync(file, "a, saved\n");
    try {
      const actual = await transcript([
        ["cabaret.home"],
        ["cabaret.stepIn", "workspaces"],
        ["cabaret.stepIn", "feature"],
        ["cabaret.workspaceDiff"],
        ["cabaret.stepIn", "a.txt"],
      ]);
      assert.equal(
        actual,
        `cabaret.home
  > inbox
  cabaret:/home/inbox:1:  │ inbox 1 │ outbox 1 │ workspaces 1 │
cabaret.stepIn at "workspaces"
  > workspaces
  cabaret:/home/workspaces:0:  ╭─────────┬──────────┬──────────────╮
cabaret.stepIn at "feature"
  > feature
  cabaret:/show/feature:0: feature
cabaret.workspaceDiff
  > feature
  cabaret:/workspace/feature:5: ○ src/a.txt +1 -1
cabaret.stepIn at "a.txt"
  > src/a.txt (feature, uncommitted)
  cabaret-blob:/src/a.txt:0: a, saved
`,
      );
      writeFileSync(file, "a, saved again\n");
      const editor = vscode.window.activeTextEditor;
      assert.ok(editor, "no active editor");
      assert.equal(editor.document.getText(), "a, saved\n");
    } finally {
      writeFileSync(file, "a\n");
    }
  });

  test("page coming back into view shows what changed while it was hidden", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder, "no workspace folder");
    const file = join(folder.uri.fsPath, "src/a.txt");
    await transcript([
      ["cabaret.home"],
      ["cabaret.stepIn", "workspaces"],
      ["cabaret.stepIn", "feature"],
      ["cabaret.workspaceDiff"],
    ]);
    const page = vscode.window.activeTextEditor?.document;
    assert.ok(page, "no active editor");
    const before = page.getText();
    await vscode.window.showTextDocument(vscode.Uri.joinPath(folder.uri, "README.md"), { preview: false });
    // Behind VS Code's back, as an agent in a terminal would.
    writeFileSync(file, "a, edited\n");
    try {
      const updated = new Promise<void>((resolve) => {
        const listener = vscode.workspace.onDidChangeTextDocument(({ document }) => {
          if (document === page) {
            listener.dispose();
            resolve();
          }
        });
      });
      await vscode.window.showTextDocument(page);
      await updated;
      assert.equal(
        `${before}---\n${page.getText()}`,
        `feature · uncommitted files
 ╭──────────┬────────────┬──────────────┬─────────────────╮
 │ overview │ [d] diff 2 │ [r] review 0 │ [w] workspace 0 │
─┴──────────┴────────────┴──────────────┘                 └─

no uncommitted files
---
feature · uncommitted files
 ╭──────────┬────────────┬──────────────┬─────────────────╮
 │ overview │ [d] diff 2 │ [r] review 0 │ [w] workspace 1 │
─┴──────────┴────────────┴──────────────┘                 └─

○ src/a.txt +1 -1
`,
      );
    } finally {
      writeFileSync(file, "a\n");
    }
  });

  test("page in view follows commits made elsewhere", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder, "no workspace folder");
    const git = (...args: string[]) => execFileSync("git", args, { cwd: folder.uri.fsPath, stdio: "ignore" });
    await transcript([["cabaret.home"], ["cabaret.stepIn", "outbox"], ["cabaret.stepIn", "feature"], ["cabaret.diff"]]);
    const page = vscode.window.activeTextEditor?.document;
    assert.ok(page, "no active editor");
    const before = page.getText();
    const updated = new Promise<void>((resolve) => {
      const listener = vscode.workspace.onDidChangeTextDocument(({ document }) => {
        if (document === page) {
          listener.dispose();
          resolve();
        }
      });
    });
    writeFileSync(join(folder.uri.fsPath, "src/c.txt"), "c\n");
    // Behind VS Code's back, as an agent in a terminal would.
    git("add", "src/c.txt");
    git("commit", "--message=c");
    try {
      await updated;
      assert.equal(
        `${before}---\n${page.getText()}`,
        `feature · changed files
 ╭──────────┬────────────┬──────────────┬─────────────────╮
 │ overview │ [d] diff 2 │ [r] review 0 │ [w] workspace 0 │
─┴──────────┘            └──────────────┴─────────────────┴─

◌ src/ +2
├─○ a.txt +1
╰─○ b.txt +1
---
feature · changed files
 ╭──────────┬────────────┬──────────────┬─────────────────╮
 │ overview │ [d] diff 3 │ [r] review 1 │ [w] workspace 0 │
─┴──────────┘            └──────────────┴─────────────────┴─

◌ src/ +3
├─○ a.txt +1
├─○ b.txt +1
╰─○ c.txt +1
`,
      );
    } finally {
      git("reset", "--hard", "HEAD~1");
    }
  });

  test("a landed change opens as it landed, down to the files that land brought", async () => {
    const actual = await transcript([
      ["cabaret.home"],
      ["cabaret.stepIn", "outbox"],
      ["cabaret.stepIn", "feature"],
      ["cabaret.stepUp"],
      ["cabaret.stepIn", "early"],
      ["cabaret.diff"],
      ["cabaret.stepIn", "early.txt"],
      ["cabaret.stepDown"],
      ["cabaret.stepOut"],
      ["cabaret.stepOut"],
      ["cabaret.stepOut"],
    ]);
    assert.equal(
      actual,
      `cabaret.home
  > inbox
  cabaret:/home/inbox:1:  │ inbox 1 │ outbox 1 │ workspaces 1 │
cabaret.stepIn at "outbox"
  > outbox
  cabaret:/home/outbox:5: ╰─○   feature  endorsement by test@example.com
cabaret.stepIn at "feature"
  > feature
  cabaret:/show/feature:0: feature
cabaret.stepUp
  > main
  cabaret:/show/main:0: main
cabaret.stepIn at "early"
  > early
  cabaret:/show/early:0: early · as landed
cabaret.diff
  > early
  cabaret:/diff/early:5: ○ early.txt +1
cabaret.stepIn at "early.txt"
  > early.txt (early, as landed)
  cabaret-blob:/early.txt:0: early
cabaret.stepDown
  > notes/early.md (early, as landed)
  cabaret-blob:/notes/early.md:0: early
cabaret.stepOut
  > early
  cabaret:/diff/early:5: ○ early.txt +1
cabaret.stepOut
  > early
  cabaret:/show/early:0: early · as landed
cabaret.stepOut
  > early
  cabaret:/show/early:0: early
`,
    );
  });

  test("saved CRs asking the user are problems until resolved", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0]?.uri;
    assert.ok(folder, "no workspace folder");
    const uri = vscode.Uri.joinPath(folder, "crs.txt");
    const problems = () =>
      vscode.languages.getDiagnostics(uri).map(({ message, range, severity, source }) => {
        const { start, end } = range;
        const where = `${start.line}:${start.character}-${end.character}`;
        return `${where} ${source} ${vscode.DiagnosticSeverity[severity]}: ${message}`;
      });
    writeFileSync(
      uri.fsPath,
      "a\n  // CR: rename\n// CR(test@example.com for bob@example.com): check\n// CR-soon: later\n// XCR(test@example.com): done\n",
    );
    await vscode.commands.executeCommand("cabaret.showCrs");
    assert.deepEqual(problems(), [
      "1:5-7 cabaret Information: // CR: rename",
      "4:3-24 cabaret Information: // XCR(test@example.com): done",
    ]);
    const document = await vscode.workspace.openTextDocument(uri);
    const edit = new vscode.WorkspaceEdit();
    edit.delete(uri, new vscode.Range(1, 0, 5, 0));
    const cleared = new Promise<void>((resolve) => {
      const listener = vscode.languages.onDidChangeDiagnostics(({ uris }) => {
        if (uris.some((changed) => changed.toString() === uri.toString()) && problems().length === 0) {
          listener.dispose();
          resolve();
        }
      });
    });
    await vscode.workspace.applyEdit(edit);
    await document.save();
    await cleared;
    rmSync(uri.fsPath);
  });

  test("a CR on a change's page leads to its line", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
    assert.ok(folder, "no workspace folder");
    const git = (...args: string[]) => execFileSync("git", args, { cwd: folder, stdio: "ignore" });
    writeFileSync(join(folder, "src/crs.txt"), "first\n// CR: second\n");
    git("add", "src/crs.txt");
    git("commit", "--message=crs");
    try {
      await vscode.commands.executeCommand("cabaret.openPage", "cabaret:/show/feature");
      cursorTo("CR: second");
      await vscode.commands.executeCommand("cabaret.stepIn");
      const editor = vscode.window.activeTextEditor;
      assert.equal(editor?.document.uri.fsPath, join(folder, "src/crs.txt"));
      assert.equal(editor.selection.active.line, 1);
    } finally {
      git("reset", "--hard", "HEAD~1");
    }
  });

  test("viewing as someone else shows their pages and writes nothing", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
    assert.ok(folder, "no workspace folder");
    const log = () => execFileSync("git", ["rev-parse", "refs/cabaret/changes/feature"], { cwd: folder }).toString();
    const page = () => vscode.window.activeTextEditor?.document.getText();
    await vscode.commands.executeCommand("cabaret.home");
    const yours = page();
    const before = log();
    await vscode.commands.executeCommand("cabaret.viewAs", "bob@example.com");
    try {
      assert.equal(
        page(),
        ` ╭─────────┬──────────┬──────────────╮
 │ inbox 0 │ outbox 0 │ workspaces 1 │
─┘         └──────────┴──────────────┴─

nothing waiting on bob@example.com
`,
      );
      await vscode.commands.executeCommand("cabaret.openPage", "cabaret:/show/feature");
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
    await vscode.commands.executeCommand("cabaret.home");
    assert.equal(page(), yours);
  });

  test("saving an unchanged description succeeds", async () => {
    const description = vscode.Uri.from({ scheme: "cabaret-description", path: "/feature.md" });
    const save = (text: string) => vscode.workspace.fs.writeFile(description, Buffer.from(text));
    await save("Described.\n");
    await save("Described.\n");
    await save("");
    await save("");
  });
});

suite("CR styles", () => {
  const cr = (line: number, text: string, asksYou = true, kind: PlacedCr["kind"] = "now"): PlacedCr => {
    return { path: "f", line, start: 0, end: 2, text, kind, asksYou };
  };

  test("inherited ones stay so through unsaved edits", () => {
    const inheritance = new Inheritance();
    const saved = [cr(0, "parent's"), cr(1, "own"), cr(2, "copied"), cr(3, "copied"), cr(4, "off", true, "soon")];
    inheritance.save(saved, new Set([1, 3, 4]));
    const styles = (crs: PlacedCr[], clean: boolean) =>
      crs.map((each) => `${each.text}: ${crStyle(each, inheritance.has(each, clean))}`);
    assert.deepEqual(styles(saved, true), [
      "parent's: inherited",
      "own: yours",
      "copied: inherited",
      "copied: yours",
      "off: later",
    ]);
    assert.deepEqual(styles([cr(3, "parent's"), cr(4, "own"), cr(9, "new"), cr(10, "for another", false)], false), [
      "parent's: inherited",
      "own: yours",
      "new: yours",
      "for another: others",
    ]);
  });
});
