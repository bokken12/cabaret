import * as assert from "node:assert/strict";

const id = process.env["FEATURE"];
assert.ok(id, "no FEATURE");

/** The change `.vscode-test.mjs` has checked out, titled "feature". */
export const feature = id;
