import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, useCallback, useMemo, useState } from "react";

import type { Action, Concern, Create, Concerns, Done, Place, Safeguard, SafeguardKind } from "../api.generated";
import { type Command, Keys, Pending, useCommands } from "../commands";
import { CreateDialog } from "../create";
import { host } from "../host";
import { Help, Menu, type Notice, type Point, Refusal, Toast } from "../overlays";
import { count, isStale, phrase, shortName, synced, tone, VERBS, WHY } from "../words";
import { Graph } from "./Graph";
import { layout } from "./layout";
import { namer, type Section, type SectionName, sections } from "./sections";

const HEADINGS: Record<SectionName, string> = { inbox: "Inbox", outbox: "Outbox", workspaces: "Workspaces" };

/** Over what each section says of a change, and who else owns it. */
const LABELS: Record<SectionName, [string, string]> = {
  inbox: ["Your move", "Other owners"],
  outbox: ["Next step", "Other owners"],
  workspaces: ["Checked out in", "Other owners"],
};

const EMPTY: Record<SectionName, [string, string]> = {
  inbox: ["All clear", "Nothing is waiting on you."],
  outbox: ["Nothing in flight", "Changes you own show here until they land."],
  workspaces: ["No workspaces", "Changes checked out on this device show here."],
};

function Detail({ section, concern, home }: { section: SectionName; concern: Concern; home: Concerns }) {
  const { task, shepherding, asking, awaited, workspace, owners } = concern;
  const step = shepherding?.nextStep ?? null;
  const next = step === null ? undefined : phrase(step, home.viewer, namer(home));
  // Said already where the task is to fix them.
  const crs = section === "inbox" ? (task?.what.kind === "fixCrs" ? 0 : asking) : section === "outbox" ? awaited : 0;
  const what = () => {
    if (section === "workspaces") {
      return workspace !== null && <span className="path">{workspace.path}</span>;
    }
    return <span className={tone(concern) ?? (task === null ? "theirs" : undefined)}>{todo()}</span>;
  };
  const todo = () => {
    if (section === "inbox" && task !== null) {
      switch (task.what.kind) {
        case "review":
          return `Review ${count(task.what.files, "file")}`;
        case "endorse":
          return "Endorse";
        case "fixCrs":
          return `Fix ${count(asking, "CR")}`;
        case "nextStep":
          return next;
      }
    }
    return next;
  };
  const why = section === "inbox" && task !== null ? WHY[task.urgency] : undefined;
  const others = owners.filter((owner) => owner !== home.viewer);
  return (
    <>
      <span className="detail" title={why}>
        {what()}
        {section === "workspaces" && workspace !== null && workspace.state !== "clean" && (
          <span className="tag warn">{workspace.state}</span>
        )}
        {crs > 0 && <span className="tag warn">{count(crs, "CR")}</span>}
      </span>
      <span className="owners">{others.map(shortName).join(", ")}</span>
    </>
  );
}

type Doing = Action | ({ kind: "create" } & Omit<Create, "allow">);

function ask(doing: Doing, allow: SafeguardKind[]) {
  if (doing.kind === "create") {
    const { title, place } = doing;
    return host.call("create", { title, place, allow });
  }
  return host.call("perform", { action: doing, allow });
}

type Over =
  | { kind: "help" }
  | { kind: "menu"; at: Point }
  | { kind: "page menu"; at: Point }
  | { kind: "create"; start: Place }
  | { kind: "refused"; safeguards: Safeguard[]; left: Doing[]; allow: SafeguardKind[] };

export function Home() {
  const query = useQuery({ queryKey: ["concerns"], queryFn: () => host.call("concerns", {}) });
  if (query.data === undefined) {
    return query.error === null ? null : <main className="failed">{query.error.message}</main>;
  }
  return <Loaded home={query.data} stale={query.error} />;
}

function Loaded({ home, stale }: { home: Concerns; stale: Error | null }) {
  const queries = useQueryClient();
  const all = useMemo(() => sections(home), [home]);
  const [shown, setShown] = useState<SectionName>(() => (all[0]!.count > 0 ? "inbox" : "outbox"));
  const section: Section = all.find(({ name }) => name === shown) ?? all[0]!;
  const rows = useMemo(() => layout(section.nodes).rows.map(({ node }) => node), [section]);

  const [cursors, setCursors] = useState<Partial<Record<SectionName, string>>>({});
  const kept = rows.find(({ key }) => key === cursors[section.name]);
  const cursor = kept ?? rows.find(({ about }) => about) ?? rows[0];
  const [anchor, setAnchor] = useState<string>();
  const [over, setOver] = useState<Over>();
  const [notice, setNotice] = useState<Notice>();
  const close = useCallback(() => setOver(undefined), []);
  const dismiss = useCallback(() => setNotice(undefined), []);

  const index = rows.findIndex(({ key }) => key === cursor?.key);
  const anchored = rows.findIndex(({ key }) => key === anchor);
  const range = anchored < 0 ? [] : rows.slice(Math.min(anchored, index), Math.max(anchored, index) + 1);
  const selected = range.filter(({ about, concern }) => about && concern.land === null);
  const targets = anchored >= 0 ? selected : cursor === undefined || cursor.concern.land !== null ? [] : [cursor];

  const moveTo = (key: string) => setCursors({ ...cursors, [section.name]: key });
  const move = (to: number) => {
    const row = rows[Math.max(0, Math.min(rows.length - 1, to))];
    if (row !== undefined) {
      moveTo(row.key);
    }
  };
  const go = (name: SectionName) => {
    setShown(name);
    setAnchor(undefined);
  };
  const beside = (by: number) => {
    const next = all[all.indexOf(section) + by];
    if (next !== undefined) {
      go(next.name);
    }
  };
  const open = (key: string) => host.open(rows.find((row) => row.key === key)!.concern.change);

  const work = useMutation({
    /** Do `actions` one after another, up to one refused, `allow` being for the first. */
    async mutationFn({ actions, allow }: { actions: Doing[]; allow: SafeguardKind[] }) {
      const done: Done[] = [];
      for (const [at, action] of actions.entries()) {
        const performed = await ask(action, at === 0 ? allow : []);
        if (performed.kind === "refused") {
          return { done, refused: performed.safeguards, left: actions.slice(at) };
        }
        done.push(performed);
        if (!performed.complete) {
          break;
        }
      }
      return { done };
    },
    onSuccess({ done, refused, left }, { allow }) {
      if (done.length > 0) {
        setNotice({ text: done.map(({ report }) => report).join("; "), failed: false });
        setAnchor(undefined);
        const created = done.at(-1)!.created;
        if (created !== null) {
          moveTo(created);
        }
      }
      if (refused !== undefined) {
        // Those already allowed count for the action they were allowed for alone.
        const before = done.length === 0 ? allow : [];
        setOver({ kind: "refused", safeguards: refused, left, allow: [...before, ...refused.map(({ kind }) => kind)] });
      }
    },
    onError: (error) => setNotice({ text: error.message, failed: true }),
    onSettled: () => queries.invalidateQueries(),
  });
  const perform = (actions: Doing[], allow: SafeguardKind[] = []) => work.mutate({ actions, allow });

  const called = namer(home);
  const create = (start: Place) => setOver({ kind: "create", start });
  const these = targets.map(({ concern }) => concern.change);
  const each = (
    keys: string[],
    label: string,
    action: (concern: Concern) => Action,
    // Rows have parents first, as most actions are to.
    ordered = targets,
  ): Command => ({
    keys,
    label,
    onChange: true,
    run: () => ordered.length > 0 && perform(ordered.map(({ concern }) => action(concern))),
  });
  const archived = cursor?.concern.archived ?? false;
  const commands: Command[] = [
    { keys: ["j"], label: "Down", run: () => move(index + 1) },
    { keys: ["k"], label: "Up", run: () => move(index - 1) },
    { keys: ["g", "g"], label: "To the top", run: () => move(0) },
    { keys: ["G"], label: "To the bottom", run: () => move(rows.length - 1) },
    { keys: ["h"], label: "Tab to the left", run: () => beside(-1) },
    { keys: ["l"], label: "Tab to the right", run: () => beside(1) },
    {
      keys: ["V"],
      label: "Select from here",
      run: () => setAnchor(anchor === undefined ? cursor?.key : undefined),
    },
    { keys: ["Escape"], label: "Clear", run: () => (notice === undefined ? setAnchor(undefined) : dismiss()) },
    { keys: ["R"], label: "Reload", onPage: true, run: () => void queries.invalidateQueries() },
    { keys: ["?"], label: "Keys", onPage: true, run: () => setOver({ kind: "help" }) },
    {
      keys: ["!", "n"],
      label: "New change",
      onPage: true,
      run: () => create({ kind: "childOf", parents: [home.trunk] }),
    },
    { keys: ["Enter"], label: "Open", onChange: true, run: () => cursor !== undefined && open(cursor.key) },
    {
      keys: ["!", "c"],
      label: "Create child",
      onChange: true,
      run: () => these.length > 0 && create({ kind: "childOf", parents: these }),
    },
    {
      keys: ["!", "p", "c"],
      label: "Create parent",
      onChange: true,
      run: () => cursor !== undefined && create({ kind: "parentOf", child: cursor.concern.change }),
    },
    each(["!", "r"], "Rebase", ({ change }) => ({ kind: "rebase", change })),
    each(["!", "l"], "Land", ({ change }) => ({ kind: "land", change })),
    each(
      ["!", "a"],
      archived ? "Unarchive" : "Archive",
      ({ change }) => ({ kind: archived ? "unarchive" : "archive", change }),
      // A change with open children is not to be archived.
      archived ? targets : targets.toReversed(),
    ),
  ];
  const arrows = { j: "ArrowDown", k: "ArrowUp", h: "ArrowLeft", l: "ArrowRight" };
  const aliases = Object.entries(arrows).map(([key, arrow]) => ({
    ...commands.find(({ keys }) => keys.length === 1 && keys[0] === key)!,
    keys: [arrow],
  }));
  const pressed = useCommands(over === undefined ? [...commands, ...aliases] : []);

  const onMenu = (key: string, event: MouseEvent) => {
    event.stopPropagation();
    if (!selected.some((row) => row.key === key)) {
      setAnchor(undefined);
      moveTo(key);
    }
    setOver({ kind: "menu", at: { x: event.clientX, y: event.clientY } });
  };
  const now = new Date();
  const freshness = synced(home.synced, now);
  const [heading, note] = EMPTY[section.name];
  return (
    <>
      <header className="bar">
        <nav role="tablist">
          {all.map(({ name, count }) => (
            <button key={name} role="tab" aria-selected={name === section.name} onClick={() => go(name)}>
              {HEADINGS[name]} <span className="count">{count}</span>
            </button>
          ))}
        </nav>
        <Keys keys={["h", "l"]} />
        <span className="aside">
          {stale !== null && <span className="failed">Out of date: {stale.message}</span>}
          {isStale(home.synced, now) && <span className="tag warn">{freshness}</span>}
        </span>
        <button
          className="quiet"
          title="New change (!n)"
          aria-label="New change"
          onClick={() => create({ kind: "childOf", parents: [home.trunk] })}
        >
          +
        </button>
        <button
          className="person"
          title={home.viewer}
          aria-label="Menu"
          onClick={({ currentTarget }) => {
            const { right, bottom } = currentTarget.getBoundingClientRect();
            setOver({ kind: "page menu", at: { x: right, y: bottom + 4 } });
          }}
        >
          {shortName(home.viewer).charAt(0)}
        </button>
      </header>
      <main>
        {section.count === 0 ? (
          <div className="empty">
            <h2>{heading}</h2>
            <p>{note}</p>
          </div>
        ) : (
          <Graph
            labels={LABELS[section.name]}
            nodes={section.nodes}
            cursor={cursor?.key}
            selected={new Set(selected.map(({ key }) => key))}
            detail={(concern, about) => about && <Detail section={section.name} concern={concern} home={home} />}
            onCursor={moveTo}
            onOpen={open}
            onMenu={onMenu}
          />
        )}
      </main>
      <Pending pressed={pressed} commands={commands} />
      {work.isPending && <div className="working" role="progressbar" aria-label="Working" />}
      {notice !== undefined && <Toast notice={notice} onClose={dismiss} />}
      {over?.kind === "help" && <Help commands={commands} onClose={close} />}
      {over?.kind === "menu" && (
        <Menu
          at={over.at}
          title={selected.length > 1 ? count(selected.length, "change") : (cursor?.concern.title ?? cursor?.key ?? "")}
          commands={commands.filter(({ onChange }) => onChange)}
          onClose={close}
        />
      )}
      {over?.kind === "page menu" && (
        <Menu
          at={over.at}
          title={[home.viewer, freshness].filter((text) => text !== undefined).join(" · ")}
          commands={commands.filter(({ onPage }) => onPage)}
          onClose={close}
        />
      )}
      {over?.kind === "create" && (
        <CreateDialog
          start={over.start}
          called={called}
          onClose={close}
          onDone={(made) => {
            close();
            perform([{ kind: "create", ...made }]);
          }}
        />
      )}
      {over?.kind === "refused" && (
        <Refusal
          verb={VERBS[over.left[0]!.kind]}
          change={over.left[0]!.kind === "create" ? over.left[0]!.title : called(over.left[0]!.change)}
          viewer={home.viewer}
          safeguards={over.safeguards}
          then={over.left.length - 1}
          onClose={close}
          onProceed={() => {
            close();
            perform(over.left, over.allow);
          }}
        />
      )}
    </>
  );
}
