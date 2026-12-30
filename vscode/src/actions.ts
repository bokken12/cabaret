import { type Cabaret, type ChangeId, type Done } from "@cabaret/node";
import * as vscode from "vscode";

import { changeItems, pickChange } from "./pickChange.js";
import { doEach, notify, type Plan, type Step } from "./sequence.js";
import { calledAll, despite, perform } from "./session.js";

function askTitle(title: string): Thenable<string | undefined> {
  return vscode.window.showInputBox({ title, prompt: "Title of the new change", ignoreFocusOut: true });
}

export async function createChild(cabaret: Cabaret, parent: ChangeId): Promise<Done | undefined> {
  const title = await askTitle(`Cabaret: Create Child of ${await cabaret.called(parent)}`);
  return title === undefined ? undefined : perform(cabaret, { kind: "CreateChild", change: parent, title });
}

export async function createParent(cabaret: Cabaret, child: ChangeId): Promise<Done | undefined> {
  const title = await askTitle(`Cabaret: Create Parent of ${await cabaret.called(child)}`);
  return title === undefined ? undefined : perform(cabaret, { kind: "CreateParent", change: child, title });
}

export async function addOwner(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const owner = await vscode.window.showInputBox({
    title: `Cabaret: Add Owner of ${await cabaret.called(change)}`,
    prompt: "Email of the new owner",
    ignoreFocusOut: true,
  });
  return owner === undefined ? undefined : perform(cabaret, { kind: "AddOwner", change, owner });
}

export async function removeOwner(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const called = await cabaret.called(change);
  const { owners } = await cabaret.change(change);
  const owner = await vscode.window.showQuickPick([...owners], { title: `Cabaret: Remove Owner of ${called}` });
  return owner === undefined ? undefined : perform(cabaret, { kind: "RemoveOwner", change, owner });
}

export async function addParent(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const parent = await pickChange(cabaret, `Cabaret: Add Parent of ${await cabaret.called(change)}`);
  return parent === undefined ? undefined : perform(cabaret, { kind: "AddParent", change, parent });
}

export async function removeParent(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const called = await cabaret.called(change);
  const items = await changeItems(cabaret, (await cabaret.change(change)).parents);
  const picked = await vscode.window.showQuickPick(items, {
    title: `Cabaret: Remove Parent of ${called}`,
    placeHolder: items.length === 0 ? `${called} declares no parents` : undefined,
  });
  return picked === undefined ? undefined : perform(cabaret, { kind: "RemoveParent", change, parent: picked.change });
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
  return (await despite((allow) => cabaret.workspaceRemove(change, allow))) !== undefined;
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
 * `plan`, with `cleanup` following each step that completes: a change only queued to land still has
 * use of its workspace.
 */
function cleaningUp({ next, step }: Plan, { after, finish }: Cleanup): Plan {
  return {
    next,
    step: async (change) => {
      const done = await step(change);
      return done?.complete ? after(change, done) : done;
    },
    finish,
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
<<<<<<< opossum-scouring-qzs15fwm
  return cleanup && cleaningUp(doEach(cabaret, "land"), cleanup);
||||||| base
  if (cleanup === undefined) {
    return undefined;
  }
  return {
    next: (left) => cabaret.nextToLand(left),
    step: async (change) => {
      const landed = await perform(cabaret, change, { kind: "Land" });
      // One only queued keeps its workspace, which is still of use should it be dropped.
      return landed?.complete ? cleanup.after(change, landed) : landed;
    },
    finish: cleanup.finish,
  };
=======
  if (cleanup === undefined) {
    return undefined;
  }
  return {
    next: (left) => cabaret.nextToLand(left),
    step: async (change) => {
      const landed = await perform(cabaret, { kind: "Land", change });
      // One only queued keeps its workspace, which is still of use should it be dropped.
      return landed?.complete ? cleanup.after(change, landed) : landed;
    },
    finish: cleanup.finish,
  };
>>>>>>> banter-lethargic-qsnyrgfe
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
      const deleted = await deleteWorkspace(cabaret, change);
      return deleted ? { report: `deleted the workspace holding ${called}`, complete: true } : undefined;
    },
    finish: here === undefined ? undefined : () => deleteHereAndCloseFolder(cabaret, here),
  };
}

<<<<<<< opossum-scouring-qzs15fwm
/** Toggle whether each change is archived, asking first only where that leaves workspaces to delete. */
||||||| base
async function toggleArchived(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const { archived } = await cabaret.change(change);
  return perform(cabaret, change, { kind: archived ? "Unarchive" : "Archive" });
}

/** Endorse the change, or withdraw an endorsement. */
export async function toggleEndorsed(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const [{ endorsers }, you] = await Promise.all([cabaret.change(change), cabaret.identity()]);
  return perform(cabaret, change, { kind: endorsers.has(you) ? "Unendorse" : "Endorse" });
}

/** Put the change up for review by the next wider audience. */
export async function widenReviewing(cabaret: Cabaret, change: ChangeId): Promise<Step | undefined> {
  const widened = await despite((allow) => cabaret.widenReviewing(change, allow));
  return widened && { report: `${await cabaret.called(change)} reviewing: ${widened.done}`, complete: true };
}

/**
 * Toggle whether each change is archived, asking first only where that leaves workspaces to
 * delete. The `changes` come parents first, so unarchiving goes in that order and archiving in
 * reverse, sparing the safeguards against archived parents and open children within the selection.
 */
=======
async function toggleArchived(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const { archived } = await cabaret.change(change);
  return perform(cabaret, { kind: archived ? "Unarchive" : "Archive", change });
}

/** Endorse the change, or withdraw an endorsement. */
export async function toggleEndorsed(cabaret: Cabaret, change: ChangeId): Promise<Done | undefined> {
  const [{ endorsers }, you] = await Promise.all([cabaret.change(change), cabaret.identity()]);
  return perform(cabaret, { kind: endorsers.has(you) ? "Unendorse" : "Endorse", change });
}

/** Put the change up for review by the next wider audience. */
export async function widenReviewing(cabaret: Cabaret, change: ChangeId): Promise<Step | undefined> {
  const widened = await despite((allow) => cabaret.widenReviewing(change, allow));
  return widened && { report: `${await cabaret.called(change)} reviewing: ${widened.done}`, complete: true };
}

/**
 * Toggle whether each change is archived, asking first only where that leaves workspaces to
 * delete. The `changes` come parents first, so unarchiving goes in that order and archiving in
 * reverse, sparing the safeguards against archived parents and open children within the selection.
 */
>>>>>>> banter-lethargic-qsnyrgfe
export async function planToggleArchived(cabaret: Cabaret, changes: ChangeId[]): Promise<Plan | undefined> {
  const archiving: ChangeId[] = [];
  for (const change of changes) {
    if (!(await cabaret.change(change)).archived) {
      archiving.push(change);
    }
  }
  const dedicated = await withDedicatedWorkspaces(cabaret, archiving);
  const plan = doEach(cabaret, "toggle-archived");
  if (dedicated.size === 0) {
    return plan;
  }
  const cleanup = await confirmCleanup(cabaret, "Archive", dedicated, dedicated, []);
  return cleanup && cleaningUp(plan, cleanup);
}
