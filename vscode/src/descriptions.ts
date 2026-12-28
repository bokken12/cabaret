import { type Cabaret, type ChangeId, type SafeguardKind } from "@cabaret/node";
import * as vscode from "vscode";

import { type Pages } from "./pages.js";
import { despite, viewedCabaret } from "./session.js";

export const DESCRIPTION_SCHEME = "cabaret-description";

/** `cabaret-description:/<change>.md`: the change's description, as markdown. */
function descriptionUri(change: ChangeId): vscode.Uri {
  return vscode.Uri.from({ scheme: DESCRIPTION_SCHEME, path: `/${change}.md` });
}

export function descriptionChange(uri: vscode.Uri): ChangeId {
  const [, change] = /^\/(.+)\.md$/.exec(uri.path) ?? [];
  if (change === undefined) {
    throw new Error(`${uri.toString()} names no change`);
  }
  return change;
}

/**
 * Serves each change's description as a file to edit in place, with a save written to the
 * change's metadata. Descriptions never change underneath an editor as far as VS Code can tell,
 * so a save always goes through rather than raising a conflict.
 */
export class DescriptionProvider implements vscode.FileSystemProvider {
  readonly onDidChangeFile = new vscode.EventEmitter<vscode.FileChangeEvent[]>().event;

  watch(): vscode.Disposable {
    return new vscode.Disposable(() => undefined);
  }

  async stat(uri: vscode.Uri): Promise<vscode.FileStat> {
    return { type: vscode.FileType.File, ctime: 0, mtime: 0, size: (await this.readFile(uri)).byteLength };
  }

  async readFile(uri: vscode.Uri): Promise<Uint8Array> {
    const { description } = await viewedCabaret().change(descriptionChange(uri));
    return Buffer.from(description ?? "");
  }

  async writeFile(uri: vscode.Uri, content: Uint8Array): Promise<void> {
    const change = descriptionChange(uri);
    const text = Buffer.from(content).toString();
    await viewedCabaret().setDescription(change, text.trim() === "" ? undefined : text);
  }

  readDirectory(): never {
    throw vscode.FileSystemError.NoPermissions();
  }

  createDirectory(): never {
    throw vscode.FileSystemError.NoPermissions();
  }

  delete(): never {
    throw vscode.FileSystemError.NoPermissions();
  }

  rename(): never {
    throw vscode.FileSystemError.NoPermissions();
  }
}

export async function editDescription(change: ChangeId): Promise<void> {
  await vscode.window.showTextDocument(descriptionUri(change));
}

/** Titles are one line, so they are edited in an input box rather than a buffer like descriptions. */
export async function editTitle(cabaret: Cabaret, pages: Pages, change: ChangeId): Promise<void> {
  const called = await cabaret.called(change);
  const { title } = await cabaret.change(change);
  const edited = (
    await vscode.window.showInputBox({
      title: `Cabaret: Edit Title of ${called}`,
      value: title,
      prompt: "Title of the change, blank for none",
      ignoreFocusOut: true,
    })
  )?.trim();
  if (edited === undefined || edited === (title ?? "")) {
    return;
  }
  const setting = (allow: Set<SafeguardKind>) => cabaret.setTitle(change, edited === "" ? undefined : edited, allow);
  if ((await despite(`Retitle ${called}`, "Retitle Anyway", setting)) === undefined) {
    return;
  }
  await pages.refreshOpen();
}
