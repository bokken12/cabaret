/** The files of a view, in the folders they are in. */

import type { ChangedFile, LineCounts, ListedFile } from "../api.generated";

/** A folder is known by its path with a slash at its end, which no file's has. */
export type TreeRow = { key: string; name: string; depth: number; lines: LineCounts | null } & (
  | { kind: "file"; file: ChangedFile }
  | { kind: "folder"; files: ChangedFile[]; folded: boolean }
);

/** One may be a deleted file and a folder both. */
type Node = { name: string; listed: ListedFile[]; children: Node[] };

/** Every file in `node`, however deep. */
const within = (node: Node): ListedFile[] => [...node.listed, ...node.children.flatMap(within)];

/** Together, of those counted; binary files have no lines to add. */
function total(files: ListedFile[]): LineCounts | null {
  const counted = files.flatMap(({ lines }) => (lines?.kind === "text" ? [lines] : []));
  return counted.length === 0
    ? null
    : {
        kind: "text",
        added: counted.reduce((sum, { added }) => sum + added, 0),
        removed: counted.reduce((sum, { removed }) => sum + removed, 0),
      };
}

/**
 * The rows of `files` in the order given, leaving out those within `folded` folders. Only folders
 * that branch have rows, so a lone path within one is part of the name it leads to.
 */
export function tree(files: ListedFile[], folded: ReadonlySet<string> = new Set()): TreeRow[] {
  const root: Node = { name: "", listed: [], children: [] };
  for (const listed of files) {
    let node = root;
    for (const name of listed.file.path.split("/")) {
      // From the end, where a folder's files given together find it at once.
      let child = node.children.findLast((child) => child.name === name);
      if (child === undefined) {
        child = { name, listed: [], children: [] };
        node.children.push(child);
      }
      node = child;
    }
    node.listed.push(listed);
  }
  const rows: TreeRow[] = [];
  const add = (parent: Node, path: string, depth: number) => {
    for (const child of parent.children) {
      let [node, name] = [child, child.name];
      while (node.listed.length === 0 && node.children.length === 1) {
        node = node.children[0]!;
        name += `/${node.name}`;
      }
      for (const { file, lines } of node.listed) {
        rows.push({ kind: "file", key: file.path, name, depth, lines, file });
      }
      if (node.children.length > 0) {
        const key = `${path}${name}/`;
        const inside = node.children.flatMap(within);
        const isFolded = folded.has(key);
        const files = inside.map(({ file }) => file);
        rows.push({ kind: "folder", key, name: `${name}/`, depth, lines: total(inside), files, folded: isFolded });
        if (!isFolded) {
          add(node, key, depth + 1);
        }
      }
    }
  };
  add(root, "", 0);
  return rows;
}

/** Where a file moved or was copied from, named alone when it stayed in its folder. */
export function origin(file: ChangedFile): string | undefined {
  if (!("from" in file)) {
    return undefined;
  }
  const at = file.from.lastIndexOf("/") + 1;
  const folder = file.from.slice(0, at);
  const stayed = folder === file.path.slice(0, file.path.lastIndexOf("/") + 1);
  const from = stayed ? file.from.slice(at) : folder === "" ? `./${file.from}` : file.from;
  return `${file.kind === "Renamed" ? "moved" : "copied"} from ${from}`;
}
