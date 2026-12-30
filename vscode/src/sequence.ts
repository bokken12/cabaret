import { type Cabaret, type ChangeId, type Each } from "@cabaret/node";
import * as vscode from "vscode";

import { type Pages } from "./pages.js";
import { activeChange } from "./pickChange.js";
import { calledAll, command, despite } from "./session.js";

/** What a step of a sequence did, and whether the sequence may go on past it. */
export type Step = { report: string; complete: boolean };

/**
 * The step to run on each change of a sequence, which to go to next of those left when not parents
 * first, and what to do once every step completed. A step gives nothing when the user backed out of
 * it.
 */
export type Plan = {
  next?: (left: Set<ChangeId>) => Promise<ChangeId>;
  step: (change: ChangeId) => Promise<Step | undefined>;
  finish?: () => Promise<void>;
};

/** Do `each` to every change, asking before going despite safeguards. */
export function doEach(cabaret: Cabaret, each: Each): Plan {
  return {
    next: (left) => cabaret.nextOf(each, left),
    step: async (change) => (await despite((allow) => cabaret.performEach(each, change, allow)))?.done,
  };
}

export function notify(report: string): void {
  void vscode.window.showInformationMessage(`Cabaret: ${report}`);
}

/**
 * Like `action`, but over a selection on the home page goes through the selected changes, notifying
 * of each as it is done and stopping at the first it cannot complete. `plan` first sees every change
 * the sequence will go through, parents first, and gives the plan to run over them, or nothing when
 * the user backed out.
 */
export function sequence(
  name: string,
  pages: Pages,
  plan: (cabaret: Cabaret, changes: ChangeId[]) => Plan | Promise<Plan | undefined>,
): vscode.Disposable {
  return command(name, async (cabaret) => {
    const selected = pages.active()?.selectedChanges();
    const active = selected === undefined ? await activeChange(cabaret, pages) : undefined;
    const subjects = selected ?? (active === undefined ? [] : [active]);
    if (subjects.length === 0) {
      return;
    }
    const changes = await cabaret.parentsFirst(new Set(subjects));
    const planned = await plan(cabaret, changes);
    if (planned === undefined) {
      return;
    }
    const left = new Set(changes);
    try {
      while (left.size > 0) {
        const [first] = left;
        const change = planned.next === undefined ? first! : await planned.next(left);
        const done = await planned.step(change);
        if (done !== undefined) {
          notify(done.report);
          left.delete(change);
        }
        if (!done?.complete) {
          if (left.size > 0) {
            notify(`stopped before ${await calledAll(cabaret, left)}`);
          }
          return;
        }
      }
      await planned.finish?.();
    } finally {
      // A failure partway through still leaves the earlier steps done, so show them.
      await pages.refreshOpen();
    }
  });
}

/** What an action did, and the change it made, if any. */
export type Outcome = { report: string; created?: ChangeId };

/**
 * `!` then a key: `run` acts on the change the active page is about, found by `subject`, and says
 * what it did, or nothing when the user backed out; the page is then re-rendered to show the
 * result, or that of the change `run` created is opened instead.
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
    const { report, created } = outcome;
    notify(report);
    await (created === undefined ? pages.refreshOpen() : pages.open({ kind: "Show", change: created }));
  });
}
