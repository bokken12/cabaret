import * as assert from "node:assert/strict";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { type PlacedCr } from "@cabaret/node";
import * as vscode from "vscode";

import { crStyle, Inheritance } from "../src/crStyles.js";
import { feature } from "./fixture.js";

suite("CRs", () => {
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

  test("a line of a change opens in its workspace", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
    assert.ok(folder, "no workspace folder");
    const file = join(folder, "src/crs.txt");
    writeFileSync(file, "first\n// CR: second\n");
    try {
      await vscode.commands.executeCommand("cabaret.goTo", {
        kind: "line",
        change: feature,
        path: "src/crs.txt",
        line: 2,
      });
      const editor = vscode.window.activeTextEditor;
      assert.equal(editor?.document.uri.fsPath, file);
      assert.equal(editor.selection.active.line, 1);
    } finally {
      await vscode.commands.executeCommand("workbench.action.closeAllEditors");
      rmSync(file);
    }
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
