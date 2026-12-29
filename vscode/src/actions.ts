import { type Cabaret, type ChangeId, type SafeguardKind } from "@cabaret/node";
import * as vscode from "vscode";

import { changeItems, pickChange } from "./pickChange.js";
import { notify, type Outcome, type Plan, type Step } from "./sequence.js";
import { calledAll, despite, words } from "./session.js";

export async function rebase(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const called = await cabaret.called(change);
  const rebasing = (allow: Set<SafeguardKind>) => cabaret.rebase(change, undefined, allow);
  const rebased = await despite(`Rebase ${called}`, "Rebase Anyway", rebasing);
  if (rebased === undefined) {
    return { report: `did not rebase ${called}`, complete: false };
  }
  const rebase = rebased.done;
  const report = [
    rebase.merged.size === 0
      ? `${called} is already up to date`
      : `rebased ${called} onto ${await calledAll(cabaret, rebase.merged)}`,
  ];
  if (rebase.conflicts.size > 0) {
    report.push(`conflicts in ${words(rebase.conflicts)}`);
  }
  if (rebase.remaining.size > 0) {
    report.push(`resolve them and rebase again to continue onto ${await calledAll(cabaret, rebase.remaining)}`);
  }
  return { report: report.join("; "), complete: rebase.conflicts.size === 0 && rebase.remaining.size === 0 };
}

function askTitle(title: string): Thenable<string | undefined> {
  return vscode.window.showInputBox({ title, prompt: "Title of the new change", ignoreFocusOut: true });
}

export async function createChild(cabaret: Cabaret, parent: ChangeId): Promise<Outcome | undefined> {
  const calledParent = await cabaret.called(parent);
  const title = await askTitle(`Cabaret: Create Child of ${calledParent}`);
  if (title === undefined) {
    return undefined;
  }
  const creating = (allow: Set<SafeguardKind>) => cabaret.create(title, parent, allow);
  const created = await despite(`Create ${title}`, "Create Anyway", creating);
  if (created === undefined) {
    return undefined;
  }
  const change = created.done;
  return {
    report: `created ${await cabaret.called(change)} with parent ${calledParent}`,
    show: { kind: "Show", change },
  };
}

export async function createParent(cabaret: Cabaret, child: ChangeId): Promise<Outcome | undefined> {
  const calledChild = await cabaret.called(child);
  const title = await askTitle(`Cabaret: Create Parent of ${calledChild}`);
  if (title === undefined) {
    return undefined;
  }
  const creating = (allow: Set<SafeguardKind>) => cabaret.createParent(title, child, allow);
  const created = await despite(`Create ${title}`, "Create Anyway", creating);
  if (created === undefined) {
    return undefined;
  }
  const parent = created.done;
  return {
    report: `created ${await cabaret.called(parent)} as parent of ${calledChild}`,
    show: { kind: "Show", change: parent },
  };
}

export async function addOwner(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const called = await cabaret.called(change);
  const owner = await vscode.window.showInputBox({
    title: `Cabaret: Add Owner of ${called}`,
    prompt: "Email of the new owner",
    ignoreFocusOut: true,
  });
  if (owner === undefined) {
    return undefined;
  }
  await cabaret.addOwner(change, owner);
  return `added ${owner} as an owner of ${called}`;
}

export async function removeOwner(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const called = await cabaret.called(change);
  const { owners } = await cabaret.change(change);
  const owner = await vscode.window.showQuickPick([...owners], { title: `Cabaret: Remove Owner of ${called}` });
  if (owner === undefined) {
    return undefined;
  }
  const removing = (allow: Set<SafeguardKind>) => cabaret.removeOwner(change, owner, allow);
  if ((await despite(`Remove ${owner} as an owner of ${called}`, "Remove Anyway", removing)) === undefined) {
    return undefined;
  }
  return `removed ${owner} as an owner of ${called}`;
}

export async function addParent(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const called = await cabaret.called(change);
  const parent = await pickChange(cabaret, `Cabaret: Add Parent of ${called}`);
  if (parent === undefined) {
    return undefined;
  }
  const calledParent = await cabaret.called(parent);
  const attempt = (allow: Set<SafeguardKind>) => cabaret.addParent(change, parent, allow);
  if ((await despite(`Add ${calledParent} as a parent of ${called}`, "Add Anyway", attempt)) === undefined) {
    return undefined;
  }
  return `added ${calledParent} as a parent of ${called}`;
}

export async function removeParent(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const called = await cabaret.called(change);
  const items = await changeItems(cabaret, (await cabaret.change(change)).parents);
  const parent = (
    await vscode.window.showQuickPick(items, {
      title: `Cabaret: Remove Parent of ${called}`,
      placeHolder: items.length === 0 ? `${called} declares no parents` : undefined,
    })
  )?.change;
  if (parent === undefined) {
    return undefined;
  }
  const calledParent = await cabaret.called(parent);
  const attempt = (allow: Set<SafeguardKind>) => cabaret.removeParent(change, parent, allow);
  if ((await despite(`Remove ${calledParent} as a parent of ${called}`, "Remove Anyway", attempt)) === undefined) {
    return undefined;
  }
  return `removed ${calledParent} as a parent of ${called}`;
}

export async function fixParents(cabaret: Cabaret, change: ChangeId): Promise<string | undefined> {
  const called = await cabaret.called(change);
  const attempt = (allow: Set<SafeguardKind>) => cabaret.fixParents(change, allow);
  if ((await despite(`Fix parents of ${called}`, "Fix Anyway", attempt)) === undefined) {
    return undefined;
  }
  return `parents of ${called} are now ${await calledAll(cabaret, (await cabaret.change(change)).parents)}`;
}

/** The change among `changes` checked out in this window's workspace, if any. */
async function changeHere(cabaret: Cabaret, changes: Iterable<ChangeId>): Promise<ChangeId | undefined> {
  for (const change of changes) {
    if ((await cabaret.placement(change)).kind === "Here") {
      return change;
    }
  }
  return undefined;
}

/**
 * Once the user confirms, close every editor so unsaved files are dealt with before anything is
 * deleted.
 */
async function releaseHere(cabaret: Cabaret, change: ChangeId): Promise<boolean> {
  const called = await cabaret.called(change);
  const confirm = "Delete and Close Folder";
  const choice = await vscode.window.showWarningMessage(
    `Delete the workspace holding ${called}, which is open in this window?`,
    { modal: true, detail: "Every editor closes first, then this window's folder once the workspace is deleted." },
    confirm,
  );
  if (choice !== confirm) {
    return false;
  }
  await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  if (vscode.workspace.textDocuments.some((document) => document.isDirty)) {
    throw new Error(`kept the workspace holding ${called}, as closing its unsaved files was cancelled`);
  }
  return true;
}

/**
 * Delete this window's workspace, which is left for last as the window's `Cabaret` is opened in it.
 * Closing the folder restarts the extension host, so nothing may follow it.
 */
async function deleteHereAndCloseFolder(cabaret: Cabaret, change: ChangeId): Promise<void> {
  if (await deleteWorkspace(cabaret, change)) {
    await vscode.commands.executeCommand("workbench.action.closeFolder");
  }
}

/** Delete the workspace holding `change`, asking should safeguards refuse it; false when the user declines. */
async function deleteWorkspace(cabaret: Cabaret, change: ChangeId): Promise<boolean> {
  const called = await cabaret.called(change);
  const deleting = (allow: Set<SafeguardKind>) => cabaret.workspaceRemove(change, allow);
  return (await despite(`Delete the workspace holding ${called}`, "Delete Anyway", deleting)) !== undefined;
}

/** Those of `changes` with a workspace of their own, which nothing else is checked out in. */
async function withDedicatedWorkspaces(cabaret: Cabaret, changes: ChangeId[]): Promise<Set<ChangeId>> {
  const dedicated = new Set<ChangeId>();
  for (const change of changes) {
    const placement = await cabaret.placement(change);
    if (placement.kind !== "Nowhere" && placement.dedicated) {
      dedicated.add(change);
    }
  }
  return dedicated;
}

/** What a sequence archiving changes does with their workspaces: `after` each is done, and to `finish`. */
type Cleanup = { after: (change: ChangeId, done: Step) => Promise<Step>; finish: Plan["finish"] };

/**
 * Once the user confirms they are to `verb` `changes`, how to clean up after it. That leaves the
 * workspaces of those `dedicated` nothing to do, so deleting them is the default. Shared
 * workspaces, like main, go on to other changes.
 */
async function confirmCleanup(
  cabaret: Cabaret,
  verb: "Land" | "Archive",
  changes: Iterable<ChangeId>,
  dedicated: Set<ChangeId>,
  warnings: string[],
): Promise<Cleanup | undefined> {
  const noun = dedicated.size === 1 ? "Workspace" : "Workspaces";
  const verbAndDelete = `${verb} and Delete ${noun}`;
  const [choices, idle] =
    dedicated.size === 0
      ? [[verb], []]
      : [
          [verbAndDelete, `${verb} and Keep ${noun}`],
          [`Nothing will be left to do in the ${noun.toLowerCase()} holding ${await calledAll(cabaret, dedicated)}.`],
        ];
  const choice = await vscode.window.showWarningMessage(
    `${verb} ${await calledAll(cabaret, changes)}?`,
    { modal: true, detail: [...warnings, ...idle].join(" ") },
    ...choices,
  );
  if (choice === undefined) {
    return undefined;
  }
  const doomed = choice === verbAndDelete ? dedicated : new Set<ChangeId>();
  const here = await changeHere(cabaret, doomed);
  if (here !== undefined && !(await releaseHere(cabaret, here))) {
    return undefined;
  }
  return {
    after: async (change, done) => {
      if (!doomed.has(change) || change === here) {
        return done;
      }
      notify(done.report);
      const called = await cabaret.called(change);
      const deleted = await deleteWorkspace(cabaret, change);
      return { report: `${deleted ? "deleted" : "kept"} the workspace holding ${called}`, complete: true };
    },
    finish: here === undefined ? undefined : () => deleteHereAndCloseFolder(cabaret, here),
  };
}

/**
 * Land once the user confirms, since landing cannot be undone. Safeguards get a second
 * confirmation of their own, so a habitual Enter on the routine one cannot bypass them.
 */
export async function planLand(cabaret: Cabaret, changes: ChangeId[]): Promise<Plan | undefined> {
  const archiving: ChangeId[] = [];
  for (const change of changes) {
    if (!(await cabaret.change(change)).permanent) {
      archiving.push(change);
    }
  }
  const dedicated = await withDedicatedWorkspaces(cabaret, archiving);
  const cleanup = await confirmCleanup(cabaret, "Land", changes, dedicated, ["This cannot be undone."]);
  if (cleanup === undefined) {
    return undefined;
  }
  return {
    next: (left) => cabaret.nextToLand(left),
    step: async (change) => {
      const called = await cabaret.called(change);
      const landing = (allow: Set<SafeguardKind>) => cabaret.land(change, allow);
      const land = await despite(`Land ${called}`, "Land Anyway", landing);
      if (land === undefined) {
        return { report: `did not land ${called}`, complete: false };
      }
      const into = await cabaret.called(land.done.into);
      if (land.done.kind === "Queued") {
        // Nothing on it can land until it has, and its workspace is still of use should it be dropped.
        return { report: `queued ${called} to land into ${into}`, complete: false };
      }
      return cleanup.after(change, { report: `landed ${called} into ${into}`, complete: true });
    },
    finish: cleanup.finish,
  };
}

export async function planDeleteWorkspaces(cabaret: Cabaret, changes: ChangeId[]): Promise<Plan | undefined> {
  const here = await changeHere(cabaret, changes);
  if (here !== undefined && !(await releaseHere(cabaret, here))) {
    return undefined;
  }
  return {
    step: async (change) => {
      const called = await cabaret.called(change);
      if (change === here) {
        return { report: `left the workspace holding ${called}, open in this window, for last`, complete: true };
      }
      if (!(await deleteWorkspace(cabaret, change))) {
        return { report: `did not delete the workspace holding ${called}`, complete: false };
      }
      return { report: `deleted the workspace holding ${called}`, complete: true };
    },
    finish: here === undefined ? undefined : () => deleteHereAndCloseFolder(cabaret, here),
  };
}

async function toggleArchived(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const called = await cabaret.called(change);
  const { archived } = await cabaret.change(change);
  const [verb, done] = archived ? ["Unarchive", "unarchived"] : ["Archive", "archived"];
  const toggling = (allow: Set<SafeguardKind>) =>
    archived ? cabaret.unarchive(change, allow) : cabaret.archive(change, allow);
  if ((await despite(`${verb} ${called}`, `${verb} Anyway`, toggling)) === undefined) {
    return { report: `did not ${verb.toLowerCase()} ${called}`, complete: false };
  }
  return { report: `${done} ${called}`, complete: true };
}

/** Endorse the change, asking before endorsing despite safeguards, or withdraw an endorsement. */
export async function toggleEndorsed(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const called = await cabaret.called(change);
  const [{ endorsers }, you] = await Promise.all([cabaret.change(change), cabaret.identity()]);
  if (endorsers.has(you)) {
    await cabaret.unendorse(change);
    return { report: `withdrew endorsement of ${called}`, complete: true };
  }
  const endorsing = (allow: Set<SafeguardKind>) => cabaret.endorse(change, allow);
  if ((await despite(`Endorse ${called}`, "Endorse Anyway", endorsing)) === undefined) {
    return { report: `did not endorse ${called}`, complete: false };
  }
  return { report: `endorsed ${called}`, complete: true };
}

/** Put the change up for review by the next wider audience, asking before going despite safeguards. */
export async function widenReviewing(cabaret: Cabaret, change: ChangeId): Promise<Step> {
  const called = await cabaret.called(change);
  const widening = (allow: Set<SafeguardKind>) => cabaret.widenReviewing(change, allow);
  const widened = await despite(`Widen review of ${called}`, "Widen Anyway", widening);
  if (widened === undefined) {
    return { report: `did not widen review of ${called}`, complete: false };
  }
  return { report: `${called} reviewing: ${widened.done}`, complete: true };
}

/**
 * Toggle whether each change is archived, asking first only where that leaves workspaces to
 * delete. The `changes` come parents first, so unarchiving goes in that order and archiving in
 * reverse, sparing the safeguards against archived parents and open children within the selection.
 */
export async function planToggleArchived(cabaret: Cabaret, changes: ChangeId[]): Promise<Plan | undefined> {
  const unarchiving: ChangeId[] = [];
  const archiving: ChangeId[] = [];
  for (const change of changes) {
    ((await cabaret.change(change)).archived ? unarchiving : archiving).push(change);
  }
  const dedicated = await withDedicatedWorkspaces(cabaret, archiving);
  const order = [...unarchiving, ...archiving.reverse()];
  if (dedicated.size === 0) {
    return { order, step: (change) => toggleArchived(cabaret, change) };
  }
  const cleanup = await confirmCleanup(cabaret, "Archive", dedicated, dedicated, []);
  if (cleanup === undefined) {
    return undefined;
  }
  return {
    order,
    step: async (change) => {
      const toggled = await toggleArchived(cabaret, change);
      return toggled.complete ? cleanup.after(change, toggled) : toggled;
    },
    finish: cleanup.finish,
  };
}
