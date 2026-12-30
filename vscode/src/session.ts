import {
  type ActionKind,
  Cabaret,
  type ChangeId,
  type Done,
  type Identity,
  type Refused,
  type SafeguardKind,
} from "@cabaret/node";
import * as vscode from "vscode";

/** The cabaret workspace this window is open on. */
export function workspaceFolder(): vscode.Uri {
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri;
  if (folder === undefined) {
    throw new Error("no workspace folder open");
  }
  return folder;
}

type Session = {
  dir: string;
  cabaret: Cabaret;
  /** Whoever else pages are shown as, and the repository as they see it. */
  viewing?: { viewer: Identity; cabaret: Cabaret };
};

let session: Session | undefined;

function openSession(): Session {
  const dir = workspaceFolder().fsPath;
  if (session?.dir !== dir) {
    session = { dir, cabaret: new Cabaret(dir) };
  }
  return session;
}

/** The repository as you, whoever pages are shown as: for what goes on behind them. */
export function openCabaret(): Cabaret {
  return openSession().cabaret;
}

/** The repository as whoever pages are shown as, which refuses every write when that is not you. */
export function viewedCabaret(): Cabaret {
  const { cabaret, viewing } = openSession();
  return viewing?.cabaret ?? cabaret;
}

/** Whoever pages are shown as, when that is not you. */
export function viewer(): Identity | undefined {
  return session?.viewing?.viewer;
}

/** Show pages as `viewer`, who may be you. */
export async function viewAs(viewer: Identity): Promise<void> {
  const session = openSession();
  const { cabaret } = session;
  session.viewing = viewer === (await cabaret.identity()) ? undefined : { viewer, cabaret: cabaret.viewedBy(viewer) };
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export async function reporting(run: () => Promise<void>): Promise<void> {
  try {
    await run();
  } catch (error) {
    vscode.window.showErrorMessage(`Cabaret: ${errorMessage(error)}`);
  }
}

export function command(name: string, run: (cabaret: Cabaret) => Promise<void>): vscode.Disposable {
  return vscode.commands.registerCommand(name, () => reporting(() => run(viewedCabaret())));
}

export const words = (ids: Iterable<string>): string => [...ids].join(", ");

/** What to call each of `changes`, listed. */
export async function calledAll(cabaret: Cabaret, changes: Iterable<ChangeId>): Promise<string> {
  return words(await Promise.all([...changes].map((change) => cabaret.called(change))));
}

function isRefused(result: unknown): result is Refused {
  return typeof result === "object" && result !== null && "safeguards" in result;
}

/**
 * `attempt`, and whenever safeguards not yet allowed refuse it, asking whether to proceed anyway
 * and retrying with those allowed too; what it did once it goes ahead, undefined once the user
 * declines.
 */
export async function despite<Result>(
  attempt: (allow: Set<SafeguardKind>) => Promise<Result | Refused>,
): Promise<{ done: Result } | undefined> {
  const allow = new Set<SafeguardKind>();
  for (;;) {
    const result = await attempt(allow);
    if (!isRefused(result)) {
      return { done: result };
    }
    const { command, safeguards } = result;
    const again = safeguards.filter(({ kind }) => allow.has(kind));
    if (again.length > 0) {
      throw new Error(
        `cannot ${command}: refused by safeguards already allowed: ${words(again.map(({ kind }) => kind))}`,
      );
    }
    const proceed = "Proceed Anyway";
    const choice = await vscode.window.showWarningMessage(
      `${command} anyway?`,
      { modal: true, detail: safeguards.map(({ message }) => message).join("\n") },
      proceed,
    );
    if (choice !== proceed) {
      return undefined;
    }
    for (const { kind } of safeguards) {
      allow.add(kind);
    }
  }
}

/** Do `action` to `change`, asking before going despite safeguards; undefined once the user declines. */
export async function perform(cabaret: Cabaret, change: ChangeId, action: ActionKind): Promise<Done | undefined> {
  return (await despite((allow) => cabaret.perform(change, action, allow)))?.done;
}
