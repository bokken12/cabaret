/** What every page has around it: its bar, its keys, and what is asked and said over it. */

import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import type {
  Action,
  ChangeId,
  Create,
  Done,
  Freshness,
  Identity,
  Idle,
  Place,
  Safeguard,
  SafeguardKind,
  WorkspaceAction,
} from "./api.generated";
import { type Command, Keys, Pending, useCommands } from "./commands";
import { CreateDialog } from "./create";
import { host } from "./host";
import { refresh } from "./live";
import {
  Ask,
  Choose,
  type Choice,
  Help,
  Menu,
  type Notice,
  type Point,
  type Question,
  Refusal,
  Toast,
} from "./overlays";
import { signOut } from "./signing";
import { useViewing } from "./viewing";
import { count, isStale, shortName, synced, VERBS } from "./words";

type Doing = Action | WorkspaceAction | ({ kind: "create" } & Omit<Create, "allow">);

/** What only a host with workspaces is asked for. */
const HERE: Record<WorkspaceAction["kind"], true> = {
  commit: true,
  discard: true,
  addWorkspace: true,
  removeWorkspace: true,
  checkOut: true,
};
const isHere = (doing: Doing): doing is WorkspaceAction => doing.kind in HERE;

function request(doing: Doing, allow: SafeguardKind[]) {
  if (doing.kind === "create") {
    const { title, place } = doing;
    return host.call("create", { title, place, allow });
  }
  if (isHere(doing)) {
    return host.call("performHere", { action: doing, allow });
  }
  return host.call("perform", { action: doing, allow });
}

/** What is to be done, and what was on the way to doing it. */
type Todo = {
  actions: Doing[];
  /** What the first of them may go ahead despite. */
  allow: SafeguardKind[];
  /** Workspaces that what was already done left with nothing more to do. */
  idle: Idle[];
  /** Hears once all of it is done. */
  onAll?(): void;
};

/** That, and what hears how far it got. */
type Work = Todo & { onSettled(outcome: Outcome): void };

type Outcome = {
  done: Done[];
  refused?: Safeguard[];
  failure?: string;
  /** What is yet to be done, that refused first. */
  left: Doing[];
};

/** Do `actions` one after another, up to one refused, failing or yet to complete. */
async function work({ actions, allow }: Work): Promise<Outcome> {
  const done: Done[] = [];
  try {
    for (const [at, action] of actions.entries()) {
      const performed = await request(action, at === 0 ? allow : []);
      if (performed.kind === "refused") {
        return { done, refused: performed.safeguards, left: actions.slice(at) };
      }
      done.push(performed);
      if (!performed.complete) {
        return { done, left: actions.slice(at + 1) };
      }
    }
  } catch (error) {
    return { done, failure: (error as Error).message, left: [] };
  }
  return { done, left: [] };
}

type Over =
  | { kind: "help" }
  | { kind: "menu"; at: Point; title: string }
  | { kind: "page menu"; at: Point }
  | { kind: "create"; start: Place }
  | { kind: "choose"; choice: Choice }
  | { kind: "ask"; question: Question }
  | { kind: "refused"; safeguards: Safeguard[]; todo: Todo; called(change: ChangeId): string };

function useWork() {
  const queries = useQueryClient();
  const [over, setOver] = useState<Over>();
  const [notice, setNotice] = useState<Notice>();
  const { mutate, isPending } = useMutation({
    mutationFn: work,
    onSuccess: (outcome, { onSettled }) => onSettled(outcome),
    onSettled: () => refresh(queries),
  });
  return { over, setOver, notice, setNotice, mutate, working: isPending };
}

const WorkContext = createContext<ReturnType<typeof useWork> | undefined>(undefined);

/** Keeps what is being done, and what came of it, whichever of the pages in `children` is gone to meanwhile. */
export function Working({ children }: { children: ReactNode }) {
  return <WorkContext value={useWork()}>{children}</WorkContext>;
}

export type Shell = ReturnType<typeof useShell>;

export function useShell(props: {
  viewer: Identity;
  called(change: ChangeId): string;
  /** Hear of what was done, one or more. */
  onDone(done: Done[]): void;
}) {
  const queries = useQueryClient();
  const { as, viewAs } = useViewing();
  const { over, setOver, notice, setNotice, mutate, working } = useContext(WorkContext)!;
  // What is done can outlast the page it was asked from, which is then not to be moved or led on from.
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
      // All others go by what this page shows.
      setOver((over) => (over?.kind === "refused" ? over : undefined));
    };
  }, [setOver]);
  const start = (todo: Todo) =>
    mutate({
      ...todo,
      onSettled({ done, refused, failure, left }) {
        const reports = [...done.map(({ report }) => report), ...(failure === undefined ? [] : [failure])];
        if (reports.length > 0) {
          setNotice({ text: reports.join("; "), failed: failure !== undefined });
        }
        if (done.length > 0 && shown.current) {
          props.onDone(done);
        }
        const { allow, idle: before, onAll } = todo;
        const idle = [...before, ...done.flatMap(({ idle }) => idle ?? [])];
        if (refused !== undefined) {
          // Those already allowed count for the action they were allowed for alone.
          const allowed = done.length === 0 ? allow : [];
          const again = { actions: left, allow: [...allowed, ...refused.map(({ kind }) => kind)], idle, onAll };
          setOver({ kind: "refused", safeguards: refused, todo: again, called: props.called });
          return;
        }
        if (failure === undefined && done.at(-1)?.complete && left.length === 0) {
          onAll?.();
        }
        offerToDelete(idle);
      },
    });
  const ask = (question: Question) => setOver({ kind: "ask", question });
  /** Go on to change something, unless viewing as someone else, whose place it is not to. */
  const changing = (then: () => void) =>
    as === null
      ? then()
      : ask({
          title: "Only looking",
          subject: `Viewing as ${as}`,
          text: "Nothing can be changed until you stop.",
          answers: [{ label: "Stop viewing", run: () => viewAs(null) }],
        });
  const chooseViewer = () =>
    setOver({
      kind: "choose",
      choice: {
        title: "View as",
        options: async () => {
          const people = await host.call("people", {});
          const others = people.filter((who) => who !== props.viewer).map((who) => ({ value: who, label: who }));
          return as === null ? others : [{ value: "", label: "Yourself" }, ...others];
        },
        other: (text) => `View as ${text}`,
        onChoose: (who) => {
          if (/[<>]/.test(who)) {
            setNotice({ text: `Nobody goes by ${who}`, failed: true });
          } else if (who !== props.viewer) {
            viewAs(who === "" ? null : (who as Identity));
          }
        },
      },
    });
  const perform = (actions: Doing[], onAll?: () => void) =>
    changing(() => start({ actions, allow: [], idle: [], onAll: onAll && (() => shown.current && onAll()) }));
  /** Delete those workspaces, last any open here, which there is then nothing to show of. */
  const removeWorkspaces = async (these: Idle[]) => {
    const here = these.filter(({ here }) => here);
    // Which the core cannot see to refuse for.
    if (here.length > 0 && (await host.workspaces!.unsaved())) {
      setNotice({ text: "Save or close the unsaved files open here first", failed: true });
      return;
    }
    const last = [...these.filter(({ here }) => !here), ...here];
    const actions = last.map(({ change }) => ({ kind: "removeWorkspace" as const, change }));
    const onAll = here.length > 0 ? host.workspaces!.leave : undefined;
    changing(() => start({ actions, allow: [], idle: [], onAll }));
  };
  const about = (these: Idle[]) =>
    these.length === 1 ? props.called(these[0]!.change) : count(these.length, "change");
  const afterwards = (idle: Idle[]): Question => {
    const one = idle.length === 1;
    const closing = `${one ? "It" : "One"} is open in this window, which would close it.`;
    return {
      title: one ? "Delete its workspace too?" : "Delete their workspaces too?",
      subject: about(idle),
      text: `Nothing is left to do there. ${idle.some(({ here }) => here) ? closing : ""}`.trim(),
      otherwise: "Keep",
      answers: [{ label: "Delete", run: () => removeWorkspaces(idle) }],
    };
  };
  /** Ask whether workspaces with nothing left to do are to go, if any here are. */
  const offerToDelete = (idle: Idle[]) => {
    if (idle.length > 0 && host.workspaces !== undefined) {
      ask(afterwards(idle));
    }
  };
  return {
    viewer: props.viewer,
    called: props.called,
    over,
    setOver,
    notice,
    setNotice,
    working,
    /** Do `actions`, hearing `onAll` once all were. */
    perform,
    /** Go on with what was refused, now allowed. */
    proceed: start,
    offerToDelete,
    ask,
    changing,
    chooseViewer,
    viewing: as,
    viewAs,
    /** Delete workspaces, once sure of any that is open here. */
    deleteWorkspaces: (these: Idle[]) =>
      these.some(({ here }) => here)
        ? ask({
            title: "Delete the workspace open here?",
            subject: about(these),
            text: "This window closes it once it is deleted.",
            answers: [{ label: "Delete and close", danger: true, run: () => removeWorkspaces(these) }],
          })
        : void removeWorkspaces(these),
    create: (start: Place) => changing(() => setOver({ kind: "create", start })),
    choose: (choice: Choice) => setOver({ kind: "choose", choice }),
    menu: (at: Point, title: string) => setOver({ kind: "menu", at, title }),
    reload: () => void queries.invalidateQueries(),
  };
}

export type TabItem = { name: string; label: string; count?: number; selected: boolean; onSelect(): void };

const ARROWS: Record<string, string> = { j: "ArrowDown", k: "ArrowUp", h: "ArrowLeft", l: "ArrowRight" };

const unchanging = () => () => {};

export function Frame(props: {
  shell: Shell;
  /** What to call the page. */
  title?: string;
  tabs: TabItem[];
  commands: Command[];
  /** What Escape does, once there is nothing said to dismiss. */
  escape: { label: string; run(): void };
  /** Before the tabs. */
  lead?: ReactNode;
  trunk: ChangeId;
  /** Unless yet to be known. */
  freshness: Freshness | undefined;
  /** Why what is shown could not be brought up to date. */
  stale: Error | null;
  children: ReactNode;
}) {
  const { shell, tabs, escape, trunk, stale } = props;
  const { over, setOver, notice, setNotice, viewer, called, perform } = shell;
  useEffect(() => host.title(props.title), [props.title]);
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
    { keys: ["@"], label: "View as someone else", onPage: true, run: shell.chooseViewer },
    ...(shell.viewing === null
      ? []
      : [{ keys: [], label: "Stop viewing", onPage: true, run: () => shell.viewAs(null) }]),
    ...(host.signing === "out" ? [{ keys: [], label: "Sign out", onPage: true, run: signOut }] : []),
    { keys: ["!", "n"], label: "New change", onPage: true, run: create },
  ];
  const aliases = commands.flatMap((command) => {
    const [key = "", ...rest] = command.keys;
    return rest.length === 0 && key in ARROWS ? [{ ...command, keys: [ARROWS[key]!] }] : [];
  });
  const pressed = useCommands(over === undefined ? [...commands, ...aliases] : []);
  const now = new Date();
  const freshness = props.freshness && synced(props.freshness, now);
  const outdated = useSyncExternalStore(host.outdated?.subscribe ?? unchanging, () => host.outdated?.now() ?? false);
  const doing = over?.kind === "refused" ? over.todo.actions[0]! : undefined;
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
          {outdated && (
            <button
              className="quiet"
              title="This page is from before the server was updated"
              onClick={() => location.reload()}
            >
              Reload to update
            </button>
          )}
          {props.freshness !== undefined && isStale(props.freshness, now) && (
            <span className="tag warn">{freshness}</span>
          )}
        </span>
        <button className="quiet" title="New change (!n)" aria-label="New change" onClick={create}>
          +
        </button>
        {shell.viewing !== null && (
          <button className="viewing" title="Stop viewing as them" onClick={() => shell.viewAs(null)}>
            Viewing as {shell.viewing} ×
          </button>
        )}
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
        <Menu
          key={`${over.at.x} ${over.at.y}`}
          at={over.at}
          title={over.title}
          commands={commands.filter(({ onChange }) => onChange)}
          onClose={close}
        />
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
      {over?.kind === "ask" && <Ask {...over.question} onClose={close} />}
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
          change={doing.kind === "create" ? doing.title : over.called(doing.change)}
          viewer={viewer}
          safeguards={over.safeguards}
          then={over.todo.actions.length - 1}
          onClose={() => {
            close();
            shell.offerToDelete(over.todo.idle);
          }}
          onProceed={() => {
            close();
            shell.proceed(over.todo);
          }}
        />
      )}
    </>
  );
}
