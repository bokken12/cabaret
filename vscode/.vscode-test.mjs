import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { basename, dirname, join, relative, resolve } from "node:path";
import { defineConfig } from "@vscode/test-cli";
import { downloadAndUnzipVSCode } from "@vscode/test-electron";

const { Cabaret } = createRequire(import.meta.url)("@cabaret/node");

// Not the OS temp dir: VS Code's IPC socket lives in its user data dir, and macOS limits socket
// paths to 103 bytes, which a user data dir inside the checkout or $TMPDIR overruns.
const root = realpathSync(mkdtempSync("/tmp/cabaret-vscode-"));
process.on("exit", () => rmSync(root, { recursive: true, force: true }));

// Neither the fixture nor the extension under test sees the developer's own git config or identity.
const env = {
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_AUTHOR_NAME: "Test",
  GIT_AUTHOR_EMAIL: "test@example.com",
  GIT_COMMITTER_NAME: "Test",
  GIT_COMMITTER_EMAIL: "test@example.com",
};
Object.assign(process.env, env);

/** What `attempt` did, which safeguards must not have refused. */
async function done(attempt) {
  const result = await attempt;
  if (result?.safeguards !== undefined) {
    throw new Error(`refused: ${result.safeguards.map(({ message }) => message).join("; ")}`);
  }
  return result;
}

/**
 * A trunk `main` that `early` has landed in, and `feature` on it adding two files, checked out in
 * the `workspace` returned, with the id of each.
 */
async function fixture() {
  const workspace = join(root, "main");
  mkdirSync(workspace, { recursive: true });
  const git = (...args) => execFileSync("git", args, { cwd: workspace, stdio: "ignore" });
  const write = (files) => {
    for (const [path, content] of Object.entries(files)) {
      mkdirSync(dirname(join(workspace, path)), { recursive: true });
      writeFileSync(join(workspace, path), content);
    }
  };
  git("init", "--initial-branch=main");
  write({ "README.md": "# fixture\n" });
  git("add", ".");
  git("commit", "--message=initial");
  const cabaret = new Cabaret(workspace);
  const perform = (action) => done(cabaret.perform(action, []));
  const { created: early } = await perform({ kind: "CreateChild", change: "main", title: "early" });
  await done(cabaret.workspaceSwitch(early, []));
  write({ "early.txt": "early\n", "notes/early.md": "early\n" });
  await done(cabaret.commit(early, [], []));
  await done(cabaret.workspaceSwitch("main", []));
  // Reviewed and endorsed, so that the land leaves nothing of it on the home page.
  const { tip } = await cabaret.change(early);
  await perform({ kind: "Mark", change: early, tip, paths: ["early.txt", "notes/early.md"] });
  await perform({ kind: "Endorse", change: early });
  await perform({ kind: "Land", change: early });
  const { created: feature } = await perform({ kind: "CreateChild", change: "main", title: "feature" });
  await done(cabaret.workspaceSwitch(feature, []));
  write({ "src/a.txt": "a\n", "src/b.txt": "b\n" });
  await done(cabaret.commit(feature, [], []));
  return { workspace, early, feature };
}

/**
 * The downloaded VS Code, copied as a macOS background-only app so that a test window never
 * takes focus. Editing `Info.plist` voids the signature, so the copy is re-signed ad hoc; that no
 * longer matches the keychain's grant to VS Code, hence its `--use-mock-keychain`.
 */
async function backgroundVSCode() {
  const executable = await downloadAndUnzipVSCode();
  const app = resolve(executable, "../../..");
  const copy = `${dirname(app)}-background`;
  if (!existsSync(copy)) {
    const staging = mkdtempSync(`${copy}-staging-`);
    const staged = join(staging, basename(app));
    execFileSync("cp", ["-Rc", app, staged]);
    execFileSync("plutil", ["-insert", "LSBackgroundOnly", "-bool", "YES", join(staged, "Contents/Info.plist")]);
    execFileSync("codesign", ["--force", "--deep", "--sign", "-", staged], { stdio: "pipe" });
    renameSync(staging, copy);
  }
  return join(copy, relative(dirname(app), executable));
}

const useInstallation = process.platform === "darwin" ? { fromPath: await backgroundVSCode() } : undefined;

const { workspace, early, feature } = await fixture();

export default defineConfig({
  files: "out/test/*.test.js",
  workspaceFolder: workspace,
  useInstallation,
  // Valued, as test-cli appends the workspace folder, which a bare unknown flag would swallow.
  // Chromium reads it only on macOS.
  launchArgs: ["--disable-extensions", "--use-mock-keychain=true", `--user-data-dir=${join(root, "user")}`],
  env: { ...env, EARLY: early, FEATURE: feature },
  mocha: { ui: "tdd", timeout: 20_000 },
});
