import { Cabaret, type ChangeId, type Refused, type SafeguardKind } from "@cabaret/node";
import * as vscode from "vscode";

/** The cabaret workspace this window is open on. */
export function workspaceFolder(): vscode.Uri {
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri;
  if (folder === undefined) {
    throw new Error("no workspace folder open");
  }
  return folder;
}

let session: { dir: string; cabaret: Cabaret } | undefined;

export function openCabaret(): Cabaret {
  const dir = workspaceFolder().fsPath;
  if (session?.dir !== dir) {
    session = { dir, cabaret: new Cabaret(dir) };
  }
  return session.cabaret;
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
  return vscode.commands.registerCommand(name, () => reporting(() => run(openCabaret())));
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
 * `attempt`, and whenever safeguards not yet allowed refuse it, asking whether to `action` anyway
 * and retrying with those allowed too; what it did once it goes ahead, undefined once the user
 * declines.
 */
export async function despite<Done>(
  action: string,
  proceed: string,
  attempt: (allow: Set<SafeguardKind>) => Promise<Done | Refused>,
): Promise<{ done: Done } | undefined> {
  const allow = new Set<SafeguardKind>();
  for (;;) {
    const result = await attempt(allow);
    if (!isRefused(result)) {
      return { done: result };
    }
    const again = result.safeguards.filter(({ kind }) => allow.has(kind));
    if (again.length > 0) {
      throw new Error(
        `cannot ${action}: refused by safeguards already allowed: ${words(again.map(({ kind }) => kind))}`,
      );
    }
    const choice = await vscode.window.showWarningMessage(
      `${action} anyway?`,
      { modal: true, detail: result.safeguards.map(({ message }) => message).join("\n") },
      proceed,
    );
    if (choice !== proceed) {
      return undefined;
    }
    for (const { kind } of result.safeguards) {
      allow.add(kind);
    }
  }
}
