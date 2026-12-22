import { type PlacedCr } from "@cabaret/node";
import * as vscode from "vscode";

import { watchRepository } from "./repository.js";
import { errorMessage, openCabaret, workspaceFolder } from "./session.js";

/**
 * Lists the `CR`s asking the user to act within the change checked out here as problems. They are
 * of what is saved, so are looked for again whenever that or the change's base may have moved.
 */
export class CrProblems implements vscode.Disposable {
  private readonly problems = vscode.languages.createDiagnosticCollection("cabaret");
  private readonly found = new vscode.EventEmitter<PlacedCr[]>();
  /** Fires with every `CR` the change adds, whoever it asks, after each search. */
  readonly onDidFind = this.found.event;
  private watching: vscode.Disposable | undefined;
  /** The latest search, as one may finish after another started since. */
  private latest = 0;
  /** Every save would fail alike, so report only the first of a run of failures. */
  private failing = false;

  /** Start looking, if this window is on a repository. */
  start(): void {
    try {
      openCabaret();
    } catch {
      return;
    }
    this.watching = watchRepository(() => this.refresh());
    void this.refresh();
  }

  dispose(): void {
    this.watching?.dispose();
    this.problems.dispose();
    this.found.dispose();
  }

  async refresh(): Promise<void> {
    if (this.watching === undefined) {
      return;
    }
    try {
      await this.search();
      this.failing = false;
    } catch (error) {
      if (!this.failing) {
        void vscode.window.showErrorMessage(`Cabaret: looking for CRs failed: ${errorMessage(error)}`);
      }
      this.failing = true;
    }
  }

  /** Bring the problems up to date and into view. */
  async show(): Promise<void> {
    await this.search();
    await vscode.commands.executeCommand("workbench.panel.markers.view.focus");
  }

  private async search(): Promise<void> {
    const search = ++this.latest;
    const crs = await openCabaret().workspaceCrs();
    if (search !== this.latest) {
      return;
    }
    const asking = crs.filter(({ kind, asksYou }) => kind === "now" && asksYou);
    this.problems.clear();
    for (const [path, inFile] of Map.groupBy(asking, (cr) => cr.path)) {
      const problems = inFile.map(({ line, start, end, text }) => {
        // Information, as a CR breaks nothing: a warning would color the file in the explorer.
        const severity = vscode.DiagnosticSeverity.Information;
        const problem = new vscode.Diagnostic(new vscode.Range(line, start, line, end), text, severity);
        problem.source = "cabaret";
        return problem;
      });
      this.problems.set(vscode.Uri.joinPath(workspaceFolder(), path), problems);
    }
    this.found.fire(crs);
  }
}
