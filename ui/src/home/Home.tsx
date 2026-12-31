/** What wants the viewer, and what they have in flight. */

import { useQuery } from "@tanstack/react-query";
import { type MouseEvent, useMemo, useState } from "react";

import type { Action, Concern, Concerns, Freshness, WorkspaceAction } from "../api.generated";
import type { Command } from "../commands";
import { layout } from "../graph/layout";
import { host } from "../host";
import { listing, type Spot } from "../list";
import { useLatest } from "../live";
import { useNavigate } from "../routes";
import { Frame, useShell } from "../shell";
import { count, phrase, shortName, tone, WHY } from "../words";
import { Graph } from "./Graph";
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

/** Where someone was on home, for them to come back to. */
export type HomePlace = { shown?: SectionName; spots: Partial<Record<SectionName, Spot>> };

type Placed = { place: HomePlace; onPlace(place: HomePlace): void };

export function Home(placed: Placed) {
  const query = useQuery({ queryKey: ["concerns"], queryFn: () => host.call("concerns", {}) });
  const latest = useLatest(null, query, [["concerns"]]);
  if (query.data === undefined) {
    return query.error === null ? null : <main className="failed">{query.error.message}</main>;
  }
  return <Loaded home={query.data} freshness={latest.data?.synced} stale={query.error ?? latest.error} {...placed} />;
}

function Loaded(props: { home: Concerns; freshness?: Freshness; stale: Error | null } & Placed) {
  const { home, freshness, stale, place, onPlace } = props;
  const navigate = useNavigate();
  const all = useMemo(() => sections(home), [home]);
  const [first] = useState<SectionName>(() => (all[0]!.count > 0 ? "inbox" : "outbox"));
  const shown = place.shown ?? first;
  const section: Section = all.find(({ name }) => name === shown) ?? all[0]!;
  const rows = useMemo(() => layout(section.nodes).rows.map(({ node }) => node), [section]);
  const byKey = new Map(rows.map((row) => [row.key, row]));

  const list = listing(
    rows.map(({ key }) => key),
    place.spots[section.name],
    (spot) => onPlace({ ...place, spots: { ...place.spots, [section.name]: spot } }),
    rows.find(({ about }) => about)?.key,
  );
  const cursor = list.cursor === undefined ? undefined : byKey.get(list.cursor);
  const selected = list.selected
    .map((key) => byKey.get(key)!)
    .filter(({ about, concern }) => about && concern.land === null);
  const selecting = list.selected.length > 0;
  const targets = selecting ? selected : cursor === undefined || cursor.concern.land !== null ? [] : [cursor];

  const open = (key: string) => {
    const { change, land } = byKey.get(key)!.concern;
    navigate({ kind: "change", change, land, tab: "overview" });
  };
  const called = namer(home);
  const shell = useShell({
    viewer: home.viewer,
    called,
    onDone(done) {
      const created = done.at(-1)!.created;
      if (created === null) {
        list.clear();
      } else {
        list.moveTo(created);
      }
    },
  });
  const { create, perform } = shell;
  const these = targets.map(({ concern }) => concern.change);
  const each = (
    keys: string[],
    label: string,
    action: (concern: Concern) => Action | WorkspaceAction,
    // Rows have parents first, as most actions are to.
    ordered = targets,
  ): Command => ({
    keys,
    label,
    onChange: true,
    run: () => ordered.length > 0 && perform(ordered.map(({ concern }) => action(concern))),
  });
  const archived = cursor?.concern.archived ?? false;
  const endorsed = targets.length > 0 && targets.every(({ concern }) => concern.endorsed);
  const workspaces = (): Command[] => {
    if (host.workspaces === undefined) {
      return [];
    }
    const { open } = host.workspaces;
    const without = targets.filter(({ concern }) => concern.workspace === null && !concern.archived);
    const removable = targets.flatMap(({ concern: { change, workspace } }) =>
      workspace === null || workspace.role === "main" ? [] : [{ change, here: workspace.here }],
    );
    return [
      each(["!", "w", "c"], "Create workspace", ({ change }) => ({ kind: "addWorkspace", change }), without),
      {
        keys: ["!", "w", "g"],
        label: "Go to workspace",
        onChange: true,
        run: () => {
          if (cursor?.concern.workspace?.here === false) {
            open(cursor.concern.change);
          }
        },
      },
      {
        keys: ["!", "w", "d"],
        label: "Delete workspace",
        onChange: true,
        run: () => removable.length > 0 && shell.deleteWorkspaces(removable),
      },
    ];
  };
  const commands: Command[] = [
    ...list.commands,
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
    each(["!", "e"], endorsed ? "Withdraw endorsement" : "Endorse", ({ change }) => ({
      kind: endorsed ? "unendorse" : "endorse",
      change,
    })),
    each(["!", "r"], "Rebase", ({ change }) => ({ kind: "rebase", change })),
    each(["!", "l"], "Land", ({ change }) => ({ kind: "land", change })),
    each(
      ["!", "a"],
      archived ? "Unarchive" : "Archive",
      ({ change }) => ({ kind: archived ? "unarchive" : "archive", change }),
      // A change with open children is not to be archived.
      archived ? targets : targets.toReversed(),
    ),
    ...workspaces(),
  ];

  const onMenu = (key: string, event: MouseEvent) => {
    event.stopPropagation();
    const among = selected.some((row) => row.key === key);
    if (!among) {
      list.moveTo(key);
    }
    const title =
      among && selected.length > 1 ? count(selected.length, "change") : (byKey.get(key)!.concern.title ?? key);
    shell.menu({ x: event.clientX, y: event.clientY }, title);
  };
  const [heading, note] = EMPTY[section.name];
  return (
    <Frame
      shell={shell}
      tabs={all.map(({ name, count }) => ({
        name,
        label: HEADINGS[name],
        count,
        selected: name === section.name,
        onSelect: () => onPlace({ ...place, shown: name }),
      }))}
      commands={commands}
      escape={{ label: "Clear", run: list.clear }}
      trunk={home.trunk}
      freshness={freshness}
      stale={stale}
    >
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
            onCursor={list.moveTo}
            onOpen={open}
            onMenu={onMenu}
          />
        )}
      </main>
    </Frame>
  );
}
