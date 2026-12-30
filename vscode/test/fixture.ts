import * as assert from "node:assert/strict";

/** The id of the change `.vscode-test.mjs` gave as `name`. */
function change(name: string): string {
  const id = process.env[name];
  assert.ok(id, `no ${name}`);
  return id;
}

export const early = change("EARLY");
export const feature = change("FEATURE");
