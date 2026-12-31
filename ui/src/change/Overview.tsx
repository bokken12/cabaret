/** What there is to know of a change besides its code. */

import { type FormEvent, type KeyboardEvent, type ReactNode, useState } from "react";

import type { Detail, Identity, Placement, Reviewing } from "../api.generated";
import type { Layout } from "../graph/layout";
import { indent, Lines, ROW } from "../graph/Lines";
import { count, shortName } from "../words";
import { lifecycle, standings } from "./lifecycle";
import type { FileAt } from "../routes";
import type { Limits, StackNode } from "./stack";

/** What putting a change at a stage asks of whom. */
const MOVES: Record<Reviewing, string> = {
  none: "Back to a draft",
  owners: "Ask owners to review",
  all: "Ask everyone to review",
};

/** The stages of a change's life, each a way to put it there. */
export function Track({ detail, onStage }: { detail: Detail; onStage?(reviewing: Reviewing): void }) {
  return (
    <ol className="track">
      {lifecycle(detail).map(({ name, note, state, reviewing }) => {
        const inside = (
          <>
            <span className="node">{state === "done" ? "✓" : ""}</span>
            <strong>{name}</strong>
            <span className="note">{note}</span>
          </>
        );
        return (
          <li key={name} className={state} aria-current={state === "current" ? "step" : undefined}>
            {reviewing === undefined || onStage === undefined || reviewing === detail.reviewing ? (
              <div className="stage">{inside}</div>
            ) : (
              <button className="stage" onClick={() => onStage(reviewing)}>
                {inside}
                <span className="move">{MOVES[reviewing]}</span>
              </button>
            )}
          </li>
        );
      })}
    </ol>
  );
}

/** Text to edit where it stands, as a line or as many. */
export function Editor(props: {
  label: string;
  text: string;
  lines: "one" | "many";
  onSave(text: string): void;
  onClose(): void;
}) {
  const { label, onSave, onClose } = props;
  // As when opened: someone else may change it meanwhile, which closing this is not to undo.
  const [text] = useState(props.text);
  const submit = (form: HTMLFormElement) => {
    const next = String(new FormData(form).get("text")).trim();
    if (next === text) {
      onClose();
    } else {
      onSave(next);
    }
  };
  const field = {
    name: "text",
    autoFocus: true,
    "aria-label": label,
    placeholder: label,
    defaultValue: text,
    onKeyDown(event: KeyboardEvent<HTMLInputElement | HTMLTextAreaElement>) {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      } else if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        submit(event.currentTarget.form!);
      }
    },
  };
  return (
    <form
      className={`editing ${props.lines}`}
      onSubmit={(event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        submit(event.currentTarget);
      }}
    >
      {props.lines === "one" ? <input {...field} /> : <textarea rows={8} {...field} />}
      <button className="primary">Save</button>
      <button type="button" onClick={onClose}>
        Cancel
      </button>
    </form>
  );
}

function Section(props: { title: string; note?: string; action?: ReactNode; children: ReactNode }) {
  const { title, note, action, children } = props;
  return (
    <section>
      <h3>
        {title}
        {note !== undefined && <span className="note">{note}</span>}
        {action}
      </h3>
      {children}
    </section>
  );
}

/** How far each reviewer is, and so who the change waits on. */
export function Review(props: {
  detail: Detail;
  onAdd?(): void;
  onRemove?(owner: Identity): void;
  /** Endorse, or take it back. */
  onEndorse?(): void;
}) {
  const { detail, onAdd, onRemove, onEndorse } = props;
  const rows = standings(detail);
  const waiting = rows.filter(({ state }) => state === "waiting").length;
  return (
    <Section
      title="Review"
      note={waiting > 0 ? `waiting on ${waiting} of ${rows.length}` : undefined}
      action={
        onAdd !== undefined && (
          <button className="quiet" title="Add owner (!oa)" aria-label="Add owner" onClick={onAdd}>
            +
          </button>
        )
      }
    >
      {rows.length === 0 && <p className="note">Nobody owns it</p>}
      <ul className="review">
        {rows.map(({ who, owner, endorsed, files, left, state }) => (
          <li key={who} className={state}>
            <span className="node">{state === "done" ? "✓" : ""}</span>
            <span className="who" title={who}>
              {shortName(who)}
            </span>
            <span className="note">{owner ? "owner" : "reviewer"}</span>
            <span
              className="progress"
              role="progressbar"
              aria-label={`Files read by ${shortName(who)}`}
              aria-valuemax={files}
              aria-valuenow={files - left}
            >
              <span style={{ width: `${files === 0 ? 0 : (100 * (files - left)) / files}%` }} />
            </span>
            <span className="note">{files === 0 ? "no files" : `${files - left} of ${count(files, "file")}`}</span>
            <span className="note">
              {endorsed ? "endorsed" : state === "unasked" ? "not asked yet" : owner && left === 0 ? "to endorse" : ""}
            </span>
            <span className="does">
              {onEndorse !== undefined && owner && who === detail.viewer && (left === 0 || endorsed) && (
                <button className="small" onClick={onEndorse}>
                  {endorsed ? "Withdraw" : "Endorse"}
                </button>
              )}
              {onRemove !== undefined && owner && (
                <button className="more" aria-label={`Remove ${shortName(who)}`} onClick={() => onRemove(who)}>
                  ×
                </button>
              )}
            </span>
          </li>
        ))}
      </ul>
    </Section>
  );
}

/** Its ancestors and descendants, to go to. */
export function Stack(props: {
  detail: Detail;
  layout: Layout<StackNode>;
  /** How many there are besides. */
  more: Limits;
  onMore(which: keyof Limits): void;
  cursor: string | undefined;
  onOpen(key: string): void;
  onAddParent?(): void;
  onRemoveParent?(key: string): void;
}) {
  const { detail, layout, more, onMore, cursor, onOpen, onAddParent, onRemoveParent } = props;
  const parents = new Set<string>(detail.parents.map(({ id }) => id));
  const rest = (which: keyof Limits) =>
    more[which] > 0 && (
      <button className="rest" onClick={() => onMore(which)}>
        {count(more[which], `more ${which.slice(0, -1)}`)}
      </button>
    );
  const behind = new Set<string>(detail.now?.behind.map(({ id }) => id));
  return (
    <Section
      title="Stack"
      action={
        onAddParent !== undefined && (
          <button className="quiet" title="Add parent (!pa)" aria-label="Add parent" onClick={onAddParent}>
            +
          </button>
        )
      }
    >
      {rest("ancestors")}
      <div className="graph small">
        <Lines
          layout={layout}
          lit={new Set([detail.change])}
          className={({ key }) => (key === detail.change ? "about here" : "context")}
        />
        <ul>
          {layout.rows.map(({ node: { key, title }, clear }) => (
            <li
              key={key}
              className={`${key === detail.change ? "here" : ""} ${key === cursor ? "cursor" : ""}`}
              style={{ height: ROW, paddingLeft: indent(clear) }}
            >
              <span className="name">
                <a className="title" role="link" title={title} onClick={() => onOpen(key)}>
                  {title}
                </a>
                {behind.has(key) && <span className="tag">moved on</span>}
              </span>
              {onRemoveParent !== undefined && parents.has(key) && (
                <button className="more" aria-label={`Remove parent ${title}`} onClick={() => onRemoveParent(key)}>
                  ×
                </button>
              )}
            </li>
          ))}
        </ul>
      </div>
      {rest("descendants")}
    </Section>
  );
}

/** What is in the code that wants doing something about. */
export function Troubles({ detail, onLine }: { detail: Detail; onLine(at: FileAt): void }) {
  if (detail.now === null) {
    return null;
  }
  const { conflicts, crs } = detail.now;
  return (
    <>
      {conflicts.length > 0 && (
        <Section title="Conflicts">
          <ul className="places broken">
            {conflicts.map(({ path, line }) => (
              <li key={`${path}:${line}`}>
                <a role="link" onClick={() => onLine({ path, line })}>
                  {path}:{line}
                </a>
              </li>
            ))}
          </ul>
        </Section>
      )}
      {crs.length > 0 && (
        <Section title="CRs">
          <ul className="places">
            {crs.map(({ path, line, text, asked }) => (
              <li key={`${path}:${line}`} className="crs">
                <p>{text}</p>
                <a role="link" onClick={() => onLine({ path, line })}>
                  {path}:{line}
                </a>
                <span className="note">
                  {asked.map((who) => (who === detail.viewer ? "you" : shortName(who))).join(", ")}
                </span>
              </li>
            ))}
          </ul>
        </Section>
      )}
    </>
  );
}

/** Where a change is checked out, or could be. */
export function Workspace(props: {
  placement: Placement;
  /** Each left out where it cannot be done. */
  onOpen?(): void;
  onUncommitted(): void;
  onCheckOut?(): void;
  onCreate?(): void;
  onDelete?(): void;
}) {
  const { placement, onOpen, onUncommitted, onCheckOut, onCreate, onDelete } = props;
  const button = (label: string, run?: () => void) =>
    run !== undefined && (
      <button className="quiet" onClick={run}>
        {label}
      </button>
    );
  return (
    <section className="workspace">
      <h3>Workspace</h3>
      {placement.kind === "nowhere" ? (
        <p className="note">Not checked out</p>
      ) : (
        <p>
          <span className="path">{placement.path}</span>
          {placement.here && <span className="note">open here</span>}
          {placement.state === "uncommitted" && (
            <button className="tag warn" onClick={onUncommitted}>
              uncommitted
            </button>
          )}
          {placement.state === "missing" && <span className="tag warn">missing</span>}
        </p>
      )}
      <footer>
        {button("Open", onOpen)}
        {button("Check out here", onCheckOut)}
        {button("Create", onCreate)}
        {button("Delete", onDelete)}
      </footer>
    </section>
  );
}
