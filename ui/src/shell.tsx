/** What every page has around it: its bar, its keys, and what is asked and said over it. */

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useCallback, useState } from "react";

import type {
  Action,
  ChangeId,
  Create,
  Done,
  Freshness,
  Identity,
  Place,
  Safeguard,
  SafeguardKind,
} from "./api.generated";
import { type Command, Keys, Pending, useCommands } from "./commands";
import { CreateDialog } from "./create";
import { host } from "./host";
import { Choose, type Choice, Help, Menu, type Notice, type Point, Refusal, Toast } from "./overlays";
import { isStale, shortName, synced, VERBS } from "./words";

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
  | { kind: "menu"; at: Point; title: string }
  | { kind: "page menu"; at: Point }
  | { kind: "create"; start: Place }
  | { kind: "choose"; choice: Choice }
  | { kind: "refused"; safeguards: Safeguard[]; left: Doing[]; allow: SafeguardKind[] };

export type Shell = ReturnType<typeof useShell>;

export function useShell(props: {
  viewer: Identity;
  called(change: ChangeId): string;
  /** Hear of what was done, one or more. */
  onDone(done: Done[]): void;
}) {
  const queries = useQueryClient();
  const [over, setOver] = useState<Over>();
  const [notice, setNotice] = useState<Notice>();
  const work = useMutation({
    /** Do `actions` one after another, up to one refused, `allow` being for the first. */
    async mutationFn({ actions, allow }: { actions: Doing[]; allow: SafeguardKind[]; onAll?(): void }) {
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
    onSuccess({ done, refused, left }, { allow, onAll }) {
      if (done.length > 0) {
        setNotice({ text: done.map(({ report }) => report).join("; "), failed: false });
        props.onDone(done);
      }
      if (refused === undefined) {
        onAll?.();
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
  return {
    viewer: props.viewer,
    called: props.called,
    over,
    setOver,
    notice,
    setNotice,
    working: work.isPending,
    /** Do `actions`, hearing `onAll` once all were. */
    perform: (actions: Doing[], allow: SafeguardKind[] = [], onAll?: () => void) =>
      work.mutate({ actions, allow, onAll }),
    create: (start: Place) => setOver({ kind: "create", start }),
    choose: (choice: Choice) => setOver({ kind: "choose", choice }),
    menu: (at: Point, title: string) => setOver({ kind: "menu", at, title }),
    reload: () => void queries.invalidateQueries(),
  };
}

export type TabItem = { name: string; label: string; count?: number; selected: boolean; onSelect(): void };

const ARROWS: Record<string, string> = { j: "ArrowDown", k: "ArrowUp", h: "ArrowLeft", l: "ArrowRight" };

export function Frame(props: {
  shell: Shell;
  tabs: TabItem[];
  commands: Command[];
  /** What Escape does, once there is nothing said to dismiss. */
  escape: { label: string; run(): void };
  /** Before the tabs. */
  lead?: ReactNode;
  trunk: ChangeId;
  freshness: Freshness;
  /** Why what is shown could not be brought up to date. */
  stale: Error | null;
  children: ReactNode;
}) {
  const { shell, tabs, escape, trunk, stale } = props;
  const { over, setOver, notice, setNotice, viewer, called, perform } = shell;
  const close = useCallback(() => setOver(undefined), [setOver]);
  const dismiss = useCallback(() => setNotice(undefined), [setNotice]);
  const beside = (by: number) => tabs[tabs.findIndex(({ selected }) => selected) + by]?.onSelect();
  const create = () => shell.create({ kind: "childOf", parents: [trunk] });
  const commands: Command[] = [
    ...props.commands,
    { keys: ["h"], label: "Tab to the left", run: () => beside(-1) },
    { keys: ["l"], label: "Tab to the right", run: () => beside(1) },
    { keys: ["Escape"], label: escape.label, run: () => (notice === undefined ? escape.run() : dismiss()) },
    { keys: ["R"], label: "Reload", onPage: true, run: shell.reload },
    { keys: ["?"], label: "Keys", onPage: true, run: () => setOver({ kind: "help" }) },
    { keys: ["!", "n"], label: "New change", onPage: true, run: create },
  ];
  const aliases = commands.flatMap((command) => {
    const [key = "", ...rest] = command.keys;
    return rest.length === 0 && key in ARROWS ? [{ ...command, keys: [ARROWS[key]!] }] : [];
  });
  const pressed = useCommands(over === undefined ? [...commands, ...aliases] : []);
  const now = new Date();
  const freshness = synced(props.freshness, now);
  const doing = over?.kind === "refused" ? over.left[0]! : undefined;
  return (
    <>
      <header className="bar">
        {props.lead}
        <nav role="tablist">
          {tabs.map(({ name, label, count, selected, onSelect }) => (
            <button key={name} role="tab" aria-selected={selected} onClick={onSelect}>
              {label} {count !== undefined && <span className="count">{count}</span>}
            </button>
          ))}
        </nav>
        <Keys keys={["h", "l"]} />
        <span className="aside">
          {stale !== null && <span className="failed">Out of date: {stale.message}</span>}
          {isStale(props.freshness, now) && <span className="tag warn">{freshness}</span>}
        </span>
        <button className="quiet" title="New change (!n)" aria-label="New change" onClick={create}>
          +
        </button>
        <button
          className="person"
          title={viewer}
          aria-label="Menu"
          onClick={({ currentTarget }) => {
            const { right, bottom } = currentTarget.getBoundingClientRect();
            setOver({ kind: "page menu", at: { x: right, y: bottom + 4 } });
          }}
        >
          {shortName(viewer).charAt(0)}
        </button>
      </header>
      {props.children}
      <Pending pressed={pressed} commands={commands} />
      {shell.working && <div className="working" role="progressbar" aria-label="Working" />}
      {notice !== undefined && <Toast notice={notice} onClose={dismiss} />}
      {over?.kind === "help" && <Help commands={commands.filter(({ keys }) => keys.length > 0)} onClose={close} />}
      {over?.kind === "menu" && (
        <Menu at={over.at} title={over.title} commands={commands.filter(({ onChange }) => onChange)} onClose={close} />
      )}
      {over?.kind === "page menu" && (
        <Menu
          at={over.at}
          title={[viewer, freshness].filter((text) => text !== undefined).join(" · ")}
          commands={commands.filter(({ onPage }) => onPage)}
          onClose={close}
        />
      )}
      {over?.kind === "choose" && <Choose {...over.choice} onClose={close} />}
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
      {over?.kind === "refused" && doing !== undefined && (
        <Refusal
          verb={VERBS[doing.kind]}
          change={doing.kind === "create" ? doing.title : called(doing.change)}
          viewer={viewer}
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
