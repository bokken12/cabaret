/** A change: what it is, where it stands, and everything done to it. */

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";

import type {
  Action,
  WorkspaceAction,
  ChangedFile,
  ChangeId,
  Detail,
  Diffed,
  DiffView,
  Freshness,
  Identity,
  OpenChange,
  RepoPath,
  Reviewing,
} from "../api.generated";
import type { Command } from "../commands";
import { parentage } from "../create";
import { layout } from "../graph/layout";
import { host } from "../host";
import { listing, type Spot } from "../list";
import { useLatest } from "../live";
import { type FileAt, type FilesRoute, type Route, type Tab, useNavigate } from "../routes";
import { Frame, useShell } from "../shell";
import { count, phrase, stepTone, why } from "../words";
import type { Cursor } from "./Drawn";
import { FileDiff } from "./FileDiff";
import { Files } from "./Files";
import { Editor, Review, Stack, Track, Troubles, Workspace } from "./Overview";
import { tree } from "./tree";
import { LIMITS, type Limits, relatives, stack } from "./stack";

type Shown = Extract<Route, { kind: "change" }>;

export function Change(route: Shown) {
  const { change, land, tab } = route;
  const navigate = useNavigate();
  const detail = useQuery({ queryKey: ["change", change, land], queryFn: () => host.call("change", { change, land }) });
  const open = useQuery({ queryKey: ["changes"], queryFn: () => host.call("changes", {}) });
  const latest = useLatest(change, detail, [
    ["change", change],
    ["files", change],
    ["diff", change],
  ]);
  // For its relatives, of which any might become one.
  const every = useLatest(null, open, [["changes"]]);
  const failure = detail.error ?? open.error ?? latest.error ?? every.error;
  if (detail.data === undefined) {
    return detail.error === null ? null : (
      <main className="failed">
        <p>{detail.error.message}</p>
        <button onClick={() => navigate({ kind: "home" })}>Home</button>
      </main>
    );
  }
  const { file, others } = route.tab === "overview" ? {} : route;
  return (
    <Loaded
      detail={detail.data}
      open={open.data?.open ?? UNKNOWN}
      freshness={latest.data?.synced}
      stale={failure}
      tab={tab}
      file={file}
      others={others}
    />
  );
}

/** What to say in place of a view's files once it has none. */
const EMPTY: Record<DiffView, [string, string]> = {
  diff: ["No files", "It is the same as its parents."],
  review: ["Nothing left to review", "You have read all that is asked of you."],
  workspace: ["Nothing uncommitted", "Its workspace is as its latest commit."],
};

/** What to say of files asked for that a view does not have. */
const GONE: Record<DiffView, string> = {
  diff: "Not changed",
  review: "Nothing left to review here",
  workspace: "Nothing uncommitted here",
};

/** The most files to diff together. */
const TOGETHER = 100;

const NONE: RepoPath[] = [];

/** Until told, which a change is shown without. */
const UNKNOWN: OpenChange[] = [];

/** How many more of its relatives to show at a time. */
const MORE = 50;

/** Where it is kept whether diffs have a side for each version. */
const SPLIT = "cabaret.split";

/** As last chosen, or else where both sides have room. */
function prefersSplit(): boolean {
  const chosen = localStorage.getItem(SPLIT);
  return chosen === null ? innerWidth >= 1200 : chosen === "true";
}

/** Whether a diff is of what the change now is. */
const isLatest = (diffed: Diffed, detail: Detail): boolean =>
  diffed.tip === detail.tip && String(diffed.bases) === String(detail.bases);

const NEXT: Record<Reviewing, { reviewing: Reviewing; label: string } | undefined> = {
  none: { reviewing: "owners", label: "Request review" },
  owners: { reviewing: "all", label: "Open to everyone" },
  all: undefined,
};

function Loaded(props: {
  detail: Detail;
  open: OpenChange[];
  freshness?: Freshness;
  stale: Error | null;
  tab: Tab;
  file?: FileAt;
  others?: RepoPath[];
}) {
  const { detail, open, freshness, stale, tab, file, others = NONE } = props;
  const { change, land, now, viewer, parents } = detail;
  const navigate = useNavigate();
  const [editing, setEditing] = useState<"title" | "description">();
  const edit = (what: "title" | "description") => shell.changing(() => setEditing(what));
  const [spots, setSpots] = useState<Partial<Record<Tab, Spot>>>({});

  const titles = useMemo(
    () =>
      new Map([
        ...parents.map(({ id, title }) => [id, title] as const),
        ...open.map(({ change, title }) => [change, title] as const),
      ]),
    [parents, open],
  );
  const called = (id: ChangeId) => (id === change ? detail.title : titles.get(id)) ?? id;
  const go = (to: ChangeId) => navigate({ kind: "change", change: to, land: null, tab: "overview" });
  /** Between views, what is diffed stays, less any line, which the other may fold away. */
  const show = (tab: Tab) =>
    navigate(
      tab === "overview" || file === undefined
        ? { kind: "change", change, land, tab }
        : { kind: "change", change, land, tab, file: { path: file.path }, others },
      "replace",
    );
  const shell = useShell({
    viewer,
    called,
    onDone(done) {
      list.clear();
      const created = done.at(-1)!.created;
      if (created !== null) {
        go(created);
      }
    },
  });
  const { perform, choose, create } = shell;
  const act = (action: Action | WorkspaceAction) => perform([action]);

  const view: DiffView | undefined = tab === "overview" ? undefined : tab;
  const listed = useQuery({
    queryKey: ["files", change, land, view ?? "diff"],
    queryFn: () => host.call("files", { change, land, view: view ?? "diff" }),
  });
  const files = listed.data?.files ?? [];
  const related = useMemo(() => relatives(detail, open), [detail, open]);
  const [limits, setLimits] = useState<Limits>(LIMITS);
  const placed = useMemo(() => layout(stack(change, related, limits)), [change, related, limits]);
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const rows = useMemo(() => tree(listed.data?.files ?? [], folded), [listed.data, folded]);
  const fold = (folder: string) => setFolded(folded.symmetricDifference(new Set([folder])));
  const list = listing(
    view === undefined ? placed.rows.map(({ node }) => node.key) : rows.map(({ key }) => key),
    spots[tab],
    (spot) => setSpots({ ...spots, [tab]: spot }),
    // On a file, so that diffs can be read in order from the top.
    view === undefined ? change : rows.find(({ kind }) => kind === "file")?.key,
  );
  const moveToFile = (path: string) => {
    setFolded(new Set([...folded].filter((folder) => !path.startsWith(folder))));
    list.moveTo(path);
  };

  const queries = useQueryClient();
  const where = JSON.stringify([tab, file?.path, others]);
  const reading = useRef(where);
  useEffect(() => {
    reading.current = where;
  }, [where]);
  const cursor = useRef<Cursor>(null);
  const [split, setSplit] = useState(prefersSplit);
  const diffOf = (paths: RepoPath[]) => ({
    queryKey: ["diff", change, land, view, paths],
    queryFn: () => host.call("diff", { change, land, view: view!, paths }),
    // Until told that something moved, so that the next file is asked for once, ahead of time.
    staleTime: Infinity,
    // Kept for `readAt` to say what was read.
    gcTime: 60 * 60 * 1000,
  });
  /** The tip that the file at `path` was last diffed at here, if it was. */
  const readAt = (path: RepoPath) =>
    queries
      .getQueryCache()
      .findAll({ queryKey: ["diff", change, land], predicate: ({ queryKey: [, , , view] }) => view !== "workspace" })
      .map(({ state }) => state as { data?: Diffed; dataUpdatedAt: number })
      .filter(({ data }) => data?.files.some(({ file }) => file.path === path))
      .sort((a, b) => a.dataUpdatedAt - b.dataUpdatedAt)
      .at(-1)?.data!.tip;
  const diffed = useQuery({ ...diffOf(file === undefined ? [] : [file.path, ...others]), enabled: file !== undefined });
  // Most of the UI's code, so loaded apart, but by when a file is opened. Suspense would hold it
  // back for a while, to not flicker.
  const drawn = useQuery({
    queryKey: ["drawn"],
    queryFn: () => import("./Drawn"),
    enabled: view !== undefined,
    staleTime: Infinity,
    structuralSharing: false,
  });
  const unshown = diffed.error ?? drawn.error;
  const shown = file === undefined ? [] : [file.path, ...others];
  const nth = files.findIndex(({ file: { path } }) => path === file?.path);
  const last = files.findLastIndex(({ file: { path } }) => shown.includes(path));
  const [previous, next] = nth < 0 ? [] : [files[nth - 1]?.file.path, files[last + 1]?.file.path];
  useEffect(() => {
    if (next !== undefined) {
      void queries.prefetchQuery(diffOf([next]));
    }
  });
  const stepTo = (path: RepoPath | undefined) => {
    if (path !== undefined) {
      moveToFile(path);
    }
    showFile(path === undefined ? undefined : { path }, "replace");
  };
  const upToFiles = () => {
    if (nth >= 0) {
      moveToFile(file!.path);
    }
    showFile(undefined, "replace");
  };
  const placement = host.workspaces === undefined ? null : (now?.placement ?? null);
  const checkOut = (then?: () => void) => perform([{ kind: "checkOut", change }], then);
  const addWorkspace = (then?: () => void) => perform([{ kind: "addWorkspace", change }], then);
  /** Do what needs the change checked out, once it is. */
  const inWorkspace = (then: () => void) => {
    if (placement?.kind !== "nowhere") {
      then();
      return;
    }
    const answers = [{ label: "Create workspace", run: () => addWorkspace(then) }];
    if (placement.switchable) {
      answers.push({ label: "Check out here", run: () => checkOut(then) });
    }
    shell.ask({
      title: "Not checked out",
      subject: called(change),
      text: placement.switchable
        ? "Check it out in this window, or in a workspace and window of its own."
        : "It would get a workspace and window of its own.",
      answers,
    });
  };
  const deleteWorkspace =
    placement?.kind === "checkedOut" && placement.role !== "main"
      ? () => shell.deleteWorkspaces([{ change, here: placement.here }])
      : undefined;
  const openWorkspace = () => inWorkspace(() => host.workspaces!.open(change));
  /** Both paths of a file that moved, so that it is the move that is recorded or undone. */
  const pathsOf = (files: ChangedFile[]) =>
    files.flatMap((file) => (file.kind === "Renamed" ? [file.from, file.path] : [file.path]));
  const commit = (files: ChangedFile[], then?: () => void) =>
    files.length > 0 && perform([{ kind: "commit", change, paths: pathsOf(files) }], then);
  const discard = (files: ChangedFile[]) => {
    const shown = listed.data?.saved;
    if (files.length === 0 || shown == null) {
      return;
    }
    shell.ask({
      title: "Discard uncommitted work?",
      subject: files.length === 1 ? files[0]!.path : count(files.length, "file"),
      text: "It is recorded nowhere else, so this cannot be undone.",
      answers: [
        { label: "Discard", danger: true, run: () => act({ kind: "discard", change, shown, paths: pathsOf(files) }) },
      ],
    });
  };
  /** Go on from the files shown, to what is left, from the first again after the last. */
  const goOn = (paths: RepoPath[]) => () => {
    // Unless the reader already went elsewhere.
    if (reading.current === where) {
      stepTo(next ?? files.map(({ file }) => file.path).find((path) => !paths.includes(path)));
    }
  };
  const commitShown = () => {
    const shown = diffed.data?.files.map(({ file }) => file) ?? [];
    commit(shown, goOn(shown.map(({ path }) => path)));
  };
  const markShown = () => {
    if (diffed.data === undefined || diffed.data.files.length === 0) {
      return;
    }
    const { tip } = diffed.data;
    const paths = diffed.data.files.map(({ file }) => file.path);
    perform([{ kind: "mark", change, land, tip, paths }], goOn(paths));
  };
  const deleted = new Set(
    diffed.data?.files.filter(({ file }) => file.kind === "Deleted").map(({ file }) => file.path),
  );
  /** In the file itself, which one deleted has not, and a land is of no workspace. */
  const goToFile =
    placement === null || deleted.size === (diffed.data?.files.length ?? 0)
      ? undefined
      : () => {
          const at = cursor.current?.at() ?? { path: file!.path, line: 1 };
          if (deleted.has(at.path)) {
            shell.setNotice({ text: `${at.path} is deleted`, failed: false });
          } else {
            goToLine(at);
          }
        };
  const besideFile = (by: 1 | -1, path: RepoPath | undefined) => () => {
    if (others.length > 0) {
      cursor.current?.file(by);
    } else if (path !== undefined) {
      stepTo(path);
    }
  };
  const inFile: Command[] = [
    { keys: ["j"], label: "Down", run: () => cursor.current?.move(1) },
    { keys: ["k"], label: "Up", run: () => cursor.current?.move(-1) },
    { keys: [" "], label: "Page down", run: () => cursor.current?.page(1) },
    { keys: ["PageDown"], label: "Page down", run: () => cursor.current?.page(1) },
    { keys: ["PageUp"], label: "Page up", run: () => cursor.current?.page(-1) },
    { keys: ["g", "g"], label: "To the top", run: () => cursor.current?.move(-Infinity) },
    { keys: ["G"], label: "To the bottom", run: () => cursor.current?.move(Infinity) },
    ...(goToFile === undefined ? [] : [{ keys: ["Enter"], label: "Go to the file", run: goToFile }]),
    { keys: ["/"], label: "Find", run: () => cursor.current?.find() },
    { keys: ["$"], label: "Next file", run: besideFile(1, next) },
    { keys: ["^"], label: "Previous file", run: besideFile(-1, previous) },
    { keys: ["s"], label: split ? "Unified" : "Split", run: () => toggleSplit() },
  ];
  const toggleSplit = () => {
    localStorage.setItem(SPLIT, String(!split));
    setSplit(!split);
  };

  const chosen = list.selected.length > 0 ? list.selected : list.cursor === undefined ? [] : [list.cursor];
  const folders = chosen.filter((key) => key.endsWith("/"));
  const targets = files
    .map(({ file }) => file)
    .filter(({ path }) => chosen.includes(path) || folders.some((folder) => path.startsWith(folder)));
  const onFolder = list.selected.length === 0 && folders[0];
  const showFile = (file: FileAt | undefined, how?: "push" | "replace", tab: DiffView = view ?? "diff") => {
    const to: FilesRoute = { kind: "change", change, land, tab, file };
    navigate(to, how);
  };
  const diff = (files: ChangedFile[]) => {
    const [first, ...rest] = files;
    if (first === undefined) {
      return;
    }
    if (files.length > TOGETHER) {
      shell.setNotice({ text: `Select at most ${TOGETHER} files to diff together`, failed: true });
      return;
    }
    if (view !== undefined) {
      moveToFile(first.path);
    }
    navigate({
      kind: "change",
      change,
      land,
      tab: view ?? "diff",
      file: { path: first.path },
      others: rest.map(({ path }) => path),
    });
  };
  const goToLine = (at: Required<FileAt>) =>
    placement === null ? showFile(at, "push", "diff") : inWorkspace(() => host.workspaces!.line({ change, ...at }));
  const mark = (files: ChangedFile[]) => {
    // Up to what was read of each, where the list has since moved on.
    const read = Map.groupBy(files, ({ path }) => readAt(path) ?? listed.data!.tip);
    if (read.size > 0) {
      perform(
        [...read].map(([tip, files]) => ({ kind: "mark", change, land, tip, paths: files.map(({ path }) => path) })),
      );
    }
  };

  const me = detail.reviewers.find(({ who }) => who === viewer);
  const owners = detail.reviewers.filter(({ owner }) => owner).map(({ who }) => who);
  const endorse = () => act({ kind: me?.endorsed ? "unendorse" : "endorse", change });
  const addOwner = () =>
    choose({
      title: "Add owner",
      options: async () =>
        (await host.call("people", {}))
          .filter((who) => !owners.includes(who))
          .map((who) => ({ value: who, label: who })),
      other: (text) => `Add ${text}`,
      onChoose: (owner) => act({ kind: "addOwner", change, owner: owner as Identity }),
    });
  const removeOwner = (owner: Identity) => act({ kind: "removeOwner", change, owner });
  const addParent = () => {
    const descendants = new Set([change, ...related.descendants]);
    const offered = parentage(open)
      .others(parents.map(({ id }) => id))
      .filter(({ change }) => !descendants.has(change));
    choose({
      title: "Add parent",
      options: async () => offered.map(({ change, title }) => ({ value: change, label: title ?? change })),
      onChoose: (parent) => act({ kind: "addParent", change, parent: parent as ChangeId }),
    });
  };
  const removeParent = (parent: ChangeId) => act({ kind: "removeParent", change, parent });

  const step = now?.nextStep ?? null;
  const wider = NEXT[detail.reviewing];
  const review = { label: `Review ${count(detail.left, "file")}`, run: () => show("review") };
  /** The one thing to do now, where the UI can. */
  const main = (): { label: string; run(): void } | undefined => {
    if (view === "workspace") {
      const some = list.selected.length > 0 ? targets : files.map(({ file }) => file);
      return some.length === 0 ? undefined : { label: `Commit ${count(some.length, "file")}`, run: () => commit(some) };
    }
    switch (step?.kind) {
      case "addCode":
        if (placement?.kind === "nowhere") {
          return placement.switchable
            ? { label: "Check out here", run: () => checkOut() }
            : { label: "Create workspace", run: openWorkspace };
        }
        if (placement?.state === "uncommitted") {
          return { label: "See uncommitted files", run: () => show("workspace") };
        }
        if (placement?.here === false) {
          return { label: "Open workspace", run: openWorkspace };
        }
        break;
      case "unarchive":
        return { label: "Unarchive", run: () => act({ kind: "unarchive", change }) };
      case "fixParents":
        return { label: "Fix parents", run: () => act({ kind: "fixParents", change }) };
      case "resolveConflicts": {
        const [conflict] = now!.conflicts;
        if (conflict !== undefined) {
          return { label: "Go to conflict", run: () => goToLine(conflict) };
        }
        break;
      }
      case "fixCrs": {
        const cr = now!.crs.find(({ asked }) => asked.includes(viewer));
        if (cr !== undefined) {
          return { label: "Go to CR", run: () => goToLine({ path: cr.path, line: cr.line }) };
        }
        break;
      }
      case "resolveParentConflicts":
      case "landParents":
        return { label: `Go to ${called(step.parents[0]!)}`, run: () => go(step.parents[0]!) };
      case "rebase":
        return { label: "Rebase", run: () => act({ kind: "rebase", change }) };
      case "requestReview":
        return { label: "Request review", run: () => act({ kind: "setReviewing", change, reviewing: "owners" }) };
      case "addOwners":
        return { label: "Add owner", run: addOwner };
      case "review":
      case "endorse":
        if ((step.kind === "review" ? step.endorsers : step.owners).includes(viewer)) {
          return { label: "Endorse", run: endorse };
        }
        break;
      case "land":
      case "landAgain":
        return { label: "Land", run: () => act({ kind: "land", change }) };
    }
    return tab !== "review" && detail.left > 0 && (land !== null || detail.reviewing !== "none") ? review : undefined;
  };
  const primary = main();
  /** What to do with the files whose diffs are shown. */
  const shownAct = () => {
    const many = others.length > 0 ? count(diffed.data?.files.length ?? 0, "file") : undefined;
    switch (view) {
      case "review":
        return {
          label: many === undefined ? "Mark reviewed" : `Mark ${many} reviewed`,
          title: "Mark reviewed (!m)",
          run: markShown,
        };
      case "workspace":
        return {
          label: many === undefined ? "Commit" : `Commit ${many}`,
          title: "Commit (!c)",
          run: commitShown,
        };
    }
  };

  const onChange = true;
  const only = (when: boolean, ...commands: Command[]) => (when ? commands : []);
  const commands: Command[] = [
    ...(file !== undefined ? inFile : list.commands.filter(({ keys }) => view !== undefined || keys[0] !== "V")),
    ...only(file === undefined, {
      keys: ["Enter"],
      label:
        view === undefined
          ? "Go to change"
          : onFolder
            ? "Fold or unfold"
            : targets.length > 1
              ? "Diff together"
              : "Open diff",
      run: () =>
        onFolder
          ? fold(onFolder)
          : view !== undefined
            ? diff(targets)
            : list.cursor !== change && go(list.cursor as ChangeId),
    }),
    ...only(view === "review", {
      keys: ["!", "m"],
      label: "Mark reviewed",
      run: () => (file === undefined ? mark(targets) : markShown()),
    }),
    ...only(
      view === "workspace",
      {
        keys: ["!", "c"],
        label: "Commit",
        run: () => (file === undefined ? commit(targets) : commitShown()),
      },
      { keys: ["!", "C"], label: "Commit all", run: () => commit(files.map(({ file }) => file)) },
      ...only(file === undefined, { keys: ["!", "-", "c"], label: "Discard", run: () => discard(targets) }),
    ),
    ...only(placement?.kind === "nowhere" && !detail.archived, {
      keys: ["!", "w", "c"],
      label: "Create workspace",
      onChange,
      run: () => addWorkspace(),
    }),
    ...only(placement?.kind === "nowhere" && placement.switchable && !detail.archived, {
      keys: ["!", "w", "o"],
      label: "Check out here",
      onChange,
      run: () => checkOut(),
    }),
    ...only(placement?.kind === "checkedOut" && !placement.here, {
      keys: ["!", "w", "g"],
      label: "Go to workspace",
      onChange,
      run: openWorkspace,
    }),
    ...only(deleteWorkspace !== undefined, {
      keys: ["!", "w", "d"],
      label: "Delete workspace",
      onChange,
      run: () => deleteWorkspace!(),
    }),
    ...only(
      now !== null,
      { keys: ["!", "t"], label: "Edit title", onChange, run: () => edit("title") },
      {
        keys: ["!", "d"],
        label: "Edit description",
        onChange,
        run: () => {
          show("overview");
          edit("description");
        },
      },
      ...only(wider !== undefined, {
        keys: ["!", "v"],
        label: wider?.label ?? "",
        onChange,
        run: () => act({ kind: "setReviewing", change, reviewing: wider!.reviewing }),
      }),
      { keys: ["!", "e"], label: me?.endorsed ? "Withdraw endorsement" : "Endorse", onChange, run: endorse },
      { keys: ["!", "r"], label: "Rebase", onChange, run: () => act({ kind: "rebase", change }) },
      { keys: ["!", "l"], label: "Land", onChange, run: () => act({ kind: "land", change }) },
      { keys: ["!", "o", "a"], label: "Add owner", onChange, run: addOwner },
      ...only(owners.length > 0, {
        keys: ["!", "o", "r"],
        label: "Remove owner",
        run: () =>
          choose({
            title: "Remove owner",
            options: async () => owners.map((who) => ({ value: who, label: who })),
            onChoose: (owner) => removeOwner(owner as Identity),
          }),
      }),
      { keys: ["!", "p", "a"], label: "Add parent", onChange, run: addParent },
      ...only(parents.length > 0, {
        keys: ["!", "p", "r"],
        label: "Remove parent",
        run: () =>
          choose({
            title: "Remove parent",
            options: async () => parents.map(({ id }) => ({ value: id, label: called(id) })),
            onChoose: (parent) => removeParent(parent as ChangeId),
          }),
      }),
      { keys: ["!", "p", "f"], label: "Fix parents", run: () => act({ kind: "fixParents", change }) },
      {
        // Where files are committed, that is what `c` is for.
        keys: view === "workspace" ? [] : ["!", "c"],
        label: "Create child",
        onChange,
        run: () => create({ kind: "childOf", parents: [change] }),
      },
      ...only(parents.length > 0, {
        keys: ["!", "p", "c"],
        label: "Create parent",
        onChange,
        run: () => create({ kind: "parentOf", child: change }),
      }),
      {
        keys: [],
        label: detail.permanent ? "Make temporary" : "Make permanent",
        onChange,
        run: () => act({ kind: "setPermanent", change, permanent: !detail.permanent }),
      },
      {
        keys: ["!", "a"],
        label: detail.archived ? "Unarchive" : "Archive",
        onChange,
        run: () => act({ kind: detail.archived ? "unarchive" : "archive", change }),
      },
    ),
  ];

  const names: [Tab, string, number?][] = [
    ["overview", "Overview"],
    ["diff", "Diff", detail.files],
    ["review", "Review", detail.left],
  ];
  if ((placement?.kind === "checkedOut" && placement.state === "uncommitted") || tab === "workspace") {
    names.push(["workspace", "Uncommitted"]);
  }
  const save = (action: Action) => perform([action], () => setEditing(undefined));
  const title = called(change);
  return (
    <Frame
      shell={shell}
      title={detail.title ?? change}
      lead={
        <button className="quiet home" title="Home (esc)" aria-label="Home" onClick={() => navigate({ kind: "home" })}>
          ‹
        </button>
      }
      tabs={names.map(([name, label, count]) => ({
        name,
        label,
        count,
        selected: name === tab,
        onSelect: () => show(name),
      }))}
      commands={commands}
      escape={
        file !== undefined
          ? { label: "All files", run: upToFiles }
          : list.selected.length > 0
            ? { label: "Clear", run: list.clear }
            : land !== null
              ? { label: "As it now is", run: () => go(change) }
              : { label: "Home", run: () => navigate({ kind: "home" }) }
      }
      trunk={detail.trunk}
      freshness={freshness}
      stale={stale}
    >
      {file !== undefined ? (
        diffed.data === undefined || drawn.data === undefined ? (
          <main>{unshown !== null && <p className="failed">{unshown.message}</p>}</main>
        ) : (
          <FileDiff
            key={view}
            file={file}
            others={others}
            diffed={diffed.data}
            drawn={drawn.data.default}
            place={nth < 0 || others.length > 0 ? undefined : { nth: nth + 1, of: files.length }}
            split={split}
            cursor={cursor}
            onSplit={toggleSplit}
            onUp={upToFiles}
            onPrevious={previous && (() => stepTo(previous))}
            onNext={next && (() => stepTo(next))}
            onFile={goToFile}
            onLatest={isLatest(diffed.data, detail) ? undefined : () => void diffed.refetch()}
            act={shownAct()}
            gone={GONE[view ?? "diff"]}
          />
        )
      ) : (
        <main className="change">
          <header className="heading">
            {editing === "title" ? (
              <Editor
                label="Title"
                lines="one"
                text={detail.title ?? ""}
                onClose={() => setEditing(undefined)}
                onSave={(text) => save({ kind: "setTitle", change, title: text === "" ? null : text })}
              />
            ) : (
              <h1
                className={now === null ? undefined : "editable"}
                title={now === null ? undefined : "Edit (!t)"}
                onClick={() => now !== null && edit("title")}
              >
                {title}
              </h1>
            )}
            {land !== null && <span className="tag">as landed</span>}
            {detail.archived && land === null && (
              <span className="tag">{detail.landed === null ? "archived" : "landed"}</span>
            )}
            {detail.permanent && <span className="tag">permanent</span>}
            {now !== null && (
              <button
                className="quiet menu"
                aria-label="Actions"
                onClick={({ currentTarget }) => {
                  const { right, bottom } = currentTarget.getBoundingClientRect();
                  shell.menu({ x: right, y: bottom + 4 }, title);
                }}
              >
                ⋯
              </button>
            )}
          </header>
          {(step !== null || primary !== undefined || land !== null) && (
            <div className="next">
              <div>
                {step !== null && (
                  <>
                    <strong className={stepTone(step)}>{phrase(step, viewer, called)}</strong>
                    <p className="note">{why(step)}</p>
                  </>
                )}
                {land !== null && <p className="note">How it was when it landed. It may have changed since.</p>}
              </div>
              {land !== null && <button onClick={() => go(change)}>As it now is</button>}
              {primary !== undefined && (
                <button className="primary" onClick={primary.run}>
                  {primary.label}
                </button>
              )}
            </div>
          )}
          {view === undefined ? (
            <>
              {parents.length > 0 && (
                <Track
                  detail={detail}
                  onStage={
                    now === null || detail.archived
                      ? undefined
                      : (reviewing) => act({ kind: "setReviewing", change, reviewing })
                  }
                />
              )}
              <div className="columns">
                <div>
                  {editing === "description" ? (
                    <Editor
                      label="Description"
                      lines="many"
                      text={detail.description ?? ""}
                      onClose={() => setEditing(undefined)}
                      onSave={(text) =>
                        save({ kind: "setDescription", change, description: text === "" ? null : text })
                      }
                    />
                  ) : (
                    (detail.description !== null || now !== null) && (
                      <div
                        className={`description ${now === null ? "" : "editable"}`}
                        title={now === null ? undefined : "Edit (!d)"}
                        // Selecting some of it to copy is no wish to edit it.
                        onClick={() => now !== null && getSelection()?.isCollapsed && edit("description")}
                      >
                        {/* CR-someday(joel): decide what descriptions are written in. Markdown is what people type and
                            what GitHub, which exports go to, renders. HTML could hold more, such as diagrams or mock-ups,
                            but has to be sanitised and is poor to edit as text. */}
                        {detail.description ?? <span className="note">Add a description</span>}
                      </div>
                    )
                  )}
                  <Troubles detail={detail} onLine={goToLine} />
                  {/* A root has no diff of its own to review. */}
                  {parents.length > 0 && (
                    <Review
                      detail={detail}
                      onAdd={now === null ? undefined : addOwner}
                      onRemove={now === null ? undefined : removeOwner}
                      onEndorse={now === null || detail.archived ? undefined : endorse}
                    />
                  )}
                  {now !== null && now.leftLanded.length > 0 && (
                    <section>
                      <h3>Landed with files left for you</h3>
                      <ul className="places">
                        {now.leftLanded.map(({ land: { commit, title }, files }) => (
                          <li key={commit}>
                            <a
                              role="link"
                              onClick={() => navigate({ kind: "change", change, land: commit, tab: "review" })}
                            >
                              {title}
                            </a>
                            <span className="note">{count(files, "file")} left</span>
                          </li>
                        ))}
                      </ul>
                    </section>
                  )}
                  {detail.lands.latest.length > 0 && (
                    <section>
                      <h3>Landed in it</h3>
                      <ul className="places">
                        {detail.lands.latest.map(({ change, commit, title }) => (
                          <li key={commit}>
                            <a
                              role="link"
                              onClick={() => navigate({ kind: "change", change, land: commit, tab: "overview" })}
                            >
                              {title}
                            </a>
                          </li>
                        ))}
                        {detail.lands.earlier && <li className="note">and earlier ones</li>}
                      </ul>
                    </section>
                  )}
                  {files.length > 0 && (
                    <section>
                      <h3>Files</h3>
                      <Files rows={rows} onOpen={(file) => diff([file])} onFold={fold} />
                    </section>
                  )}
                </div>
                <aside>
                  <Stack
                    detail={detail}
                    layout={placed}
                    more={{
                      ancestors: Math.max(0, related.ancestors.length - limits.ancestors),
                      descendants: Math.max(0, related.descendants.length - limits.descendants),
                    }}
                    onMore={(which) => setLimits({ ...limits, [which]: limits[which] + MORE })}
                    cursor={list.cursor}
                    onOpen={(key) => key !== change && go(key as ChangeId)}
                    onAddParent={now === null ? undefined : addParent}
                    onRemoveParent={now === null ? undefined : (key) => removeParent(key as ChangeId)}
                  />
                  {placement !== null && !(placement.kind === "nowhere" && detail.archived) && (
                    <Workspace
                      placement={placement}
                      onOpen={placement.kind === "checkedOut" && !placement.here ? openWorkspace : undefined}
                      onUncommitted={() => show("workspace")}
                      onCheckOut={placement.kind === "nowhere" && placement.switchable ? () => checkOut() : undefined}
                      onCreate={placement.kind === "nowhere" ? () => addWorkspace() : undefined}
                      onDelete={deleteWorkspace}
                    />
                  )}
                  <dl className="facts">
                    <div>
                      <dt>Tip</dt>
                      <dd title={detail.tip}>{detail.tip.slice(0, 10)}</dd>
                    </div>
                    {detail.landed !== null && (
                      <div>
                        <dt>Landed</dt>
                        <dd title={detail.landed}>{detail.landed.slice(0, 10)}</dd>
                      </div>
                    )}
                    <div>
                      <dt>Id</dt>
                      <dd>{change}</dd>
                    </div>
                  </dl>
                </aside>
              </div>
            </>
          ) : listed.data === undefined ? (
            listed.error !== null && <p className="failed">{listed.error.message}</p>
          ) : files.length === 0 ? (
            <div className="empty">
              <h2>{EMPTY[view][0]}</h2>
              <p>{EMPTY[view][1]}</p>
            </div>
          ) : (
            <Files
              rows={rows}
              cursor={list.cursor}
              selected={list.selected}
              onCursor={list.moveTo}
              onOpen={(file) => diff([file])}
              onFold={fold}
              acts={
                view === "review"
                  ? [{ sign: "✓", label: "Mark reviewed (!m)", run: mark }]
                  : view === "workspace"
                    ? [
                        { sign: "↩", label: "Discard (!-c)", run: discard },
                        { sign: "✓", label: "Commit (!c)", run: commit },
                      ]
                    : undefined
              }
            />
          )}
        </main>
      )}
    </Frame>
  );
}
