/** How a color theme highlights code, which VS Code does not tell webviews. */

import type { Theme } from "@cabaret/ui/messages";
import { type ParseError, parse } from "jsonc-parser";
import * as vscode from "vscode";

type Rules = Theme["tokenColors"];
type ThemeFile = { include?: string; colors?: Record<string, string>; tokenColors?: Rules | string };
type Contributed = { id?: string; label: string; uiTheme: string; path: string };

/** A theme's file over those it includes. */
async function read(file: vscode.Uri): Promise<Pick<Theme, "colors" | "tokenColors">> {
  const errors: ParseError[] = [];
  const text = new TextDecoder().decode(await vscode.workspace.fs.readFile(file));
  const theme: ThemeFile = parse(text, errors, { allowTrailingComma: true });
  if (errors.length > 0) {
    throw new Error(`${file.fsPath} is not a JSON theme`);
  }
  const { include, colors, tokenColors = [] } = theme;
  if (typeof tokenColors === "string") {
    throw new Error(`${file.fsPath} keeps its rules in ${tokenColors}`);
  }
  const base =
    include === undefined ? { colors: {}, tokenColors: [] } : await read(vscode.Uri.joinPath(file, "..", include));
  return { colors: { ...base.colors, ...colors }, tokenColors: [...base.tokenColors, ...tokenColors] };
}

/** The theme of this id, unless it is of a kind that cannot be read, such as an old `.tmTheme`. */
export async function readTheme(id: string): Promise<Theme | undefined> {
  for (const { extensionUri, packageJSON } of vscode.extensions.all) {
    const themes: Contributed[] = packageJSON.contributes?.themes ?? [];
    const theme = themes.find((theme) => (theme.id ?? theme.label) === id);
    if (theme === undefined) {
      continue;
    }
    try {
      const { colors, tokenColors } = await read(vscode.Uri.joinPath(extensionUri, theme.path));
      const customized = vscode.workspace
        .getConfiguration("editor")
        .get<{ textMateRules?: Rules }>("tokenColorCustomizations");
      return {
        type: ["vs", "hc-light"].includes(theme.uiTheme) ? "light" : "dark",
        colors,
        tokenColors: [...tokenColors, ...(customized?.textMateRules ?? [])],
      };
    } catch (error) {
      console.warn(`cabaret: cannot highlight diffs as ${id} does`, error);
      return undefined;
    }
  }
  return undefined;
}
