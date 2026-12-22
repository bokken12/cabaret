import { type Cabaret, type ChangeId, type Route } from "@cabaret/node";
import * as vscode from "vscode";

import { type Pages } from "./pages.js";
import { activeChange } from "./pickChange.js";
import { command, words } from "./session.js";

/** What a step of a sequence did, and whether the sequence may go on past it. */
export type Step = { report: string; complete: boolean };

/**
 * The step to run on each change of a sequence, the order to go through them when not top down,
 * and what to do once every step completed.
 */
export type Plan = { order?: ChangeId[]; step: (change: ChangeId) => Promise<Step>; finish?: () => Promise<void> };

/**
 * Like `action`, but over a selection on the home page `run` goes through the selected changes
 * top down, stopping at the first it cannot complete.
 */
export function sequencedAction(
  name: string,
  pages: Pages,
  run: (cabaret: Cabaret, change: ChangeId) => Promise<Step>,
): vscode.Disposable {
  return plannedSequence(name, pages, async (cabaret) => ({ step: (change) => run(cabaret, change) }));
}

/**
 * Like `sequencedAction`, but `plan` first sees every change the sequence will go through, and
 * gives the plan to run over them, or nothing when the user backed out.
 */
export function plannedSequence(
  name: string,
  pages: Pages,
  plan: (cabaret: Cabaret, changes: ChangeId[]) => Promise<Plan | undefined>,
): vscode.Disposable {
  return command(name, async (cabaret) => {
    const selected = pages.active()?.selectedChanges();
    const active = selected === undefined ? await activeChange(cabaret, pages) : undefined;
    const changes = selected ?? (active === undefined ? [] : [active]);
    if (changes.length === 0) {
      return;
    }
    const planned = await plan(cabaret, changes);
    if (planned === undefined) {
      return;
    }
    const order = planned.order ?? changes;
    const reports: string[] = [];
    try {
      for (const [index, change] of order.entries()) {
        const { report, complete } = await planned.step(change);
        reports.push(report);
        const skipped = order.slice(index + 1);
        if (!complete) {
          if (skipped.length > 0) {
            reports.push(`stopped before ${words(skipped)}`);
          }
          return;
        }
      }
      await planned.finish?.();
    } finally {
      // A failure partway through still leaves the earlier steps done, so report and show them.
      if (reports.length > 0) {
        vscode.window.showInformationMessage(`Cabaret: ${reports.join("; ")}`);
        await pages.refreshOpen();
      }
    }
  });
}

/** What an action did, and the page its result is on when not the active one. */
export type Outcome = string | { report: string; show: Route };

/**
 * `!` then a key: `run` acts on the change the active page is about, found by `subject`, and says
 * what it did, or nothing when the user backed out; the page is then re-rendered to show the
 * result, or the page `run` names is opened instead.
 */
export function action(
  name: string,
  pages: Pages,
  run: (cabaret: Cabaret, change: ChangeId) => Promise<Outcome | undefined>,
  subject: (cabaret: Cabaret, pages: Pages) => Promise<ChangeId | undefined> = activeChange,
): vscode.Disposable {
  return command(name, async (cabaret) => {
    const change = await subject(cabaret, pages);
    if (change === undefined) {
      return;
    }
    const outcome = await run(cabaret, change);
    if (outcome === undefined) {
      return;
    }
    const { report, show } = typeof outcome === "string" ? { report: outcome, show: undefined } : outcome;
    vscode.window.showInformationMessage(`Cabaret: ${report}`);
    await (show === undefined ? pages.refreshOpen() : pages.open(show));
  });
}
