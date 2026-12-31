/** Making a change, as a child of some or the parent of one. */

import { useQuery } from "@tanstack/react-query";
import { type KeyboardEvent, useId, useState } from "react";

import type { ChangeId, OpenChange, Place } from "./api.generated";
import { host } from "./host";
import { Dialog } from "./overlays";

/** Which of `open` can be the parents of a new change together. */
export function parentage(open: OpenChange[]) {
  const parentsOf = new Map(open.map(({ change, parents }) => [change, parents]));
  const ancestors = (changes: ChangeId[]): Set<ChangeId> => {
    const found = new Set(changes.flatMap((change) => parentsOf.get(change) ?? []));
    // A set iterates over what is added to it on the way.
    for (const change of found) {
      parentsOf.get(change)?.forEach((parent) => found.add(parent));
    }
    return found;
  };
  return {
    /** `parents` without the ancestors of others, which it has as ancestors anyway. */
    settle: (parents: ChangeId[]) => parents.filter((parent) => !ancestors(parents).has(parent)),
    /** What could be a parent besides `parents`. */
    others(parents: ChangeId[]): OpenChange[] {
      const taken = ancestors(parents).union(new Set(parents));
      return open.filter(({ change }) => !taken.has(change));
    },
  };
}

function Picker(props: {
  label: string;
  chosen: ChangeId[];
  /** What else to choose from, or nothing where what is chosen is settled elsewhere. */
  offered: OpenChange[] | undefined;
  called(change: ChangeId): string;
  onChange(chosen: ChangeId[]): void;
}) {
  const { label, chosen, offered, called, onChange } = props;
  const id = useId();
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  // None until asked for, so that Enter in a field left alone creates the change.
  const [at, setAt] = useState<number>();
  const words = text.toLowerCase().split(/\s+/);
  const matching = (offered ?? []).filter(({ change, title }) => {
    const name = `${title ?? ""} ${change}`.toLowerCase();
    return words.every((word) => name.includes(word));
  });
  const active = at === undefined ? undefined : matching[Math.min(at, matching.length - 1)];
  const reset = () => {
    setText("");
    setAt(undefined);
    setOpen(false);
  };
  const choose = (change: ChangeId) => {
    onChange([...chosen, change]);
    reset();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const by = event.key === "ArrowDown" ? 1 : -1;
      setOpen(true);
      setAt(at === undefined ? 0 : Math.max(0, Math.min(matching.length - 1, at + by)));
    } else if (event.key === "Enter" && open && active !== undefined) {
      choose(active.change);
    } else if (event.key === "Enter" && text !== "") {
      // What was typed names nothing, which is not to be passed over.
    } else if (event.key === "Escape" && open) {
      reset();
    } else if (event.key === "Backspace" && text === "" && chosen.length > 0) {
      onChange(chosen.slice(0, -1));
    } else {
      return;
    }
    event.preventDefault();
  };
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <div className={offered === undefined ? "picker settled" : "picker"}>
        {chosen.map((change) => (
          <span key={change} className="chip">
            <span>{called(change)}</span>
            {offered !== undefined && (
              <button
                type="button"
                tabIndex={-1}
                aria-label={`Remove ${called(change)}`}
                onClick={() => onChange(chosen.filter((each) => each !== change))}
              >
                ×
              </button>
            )}
          </span>
        ))}
        {offered !== undefined && (
          <input
            id={id}
            role="combobox"
            autoComplete="off"
            aria-expanded={open}
            aria-controls={`${id}-list`}
            aria-activedescendant={active === undefined ? undefined : `${id}-${active.change}`}
            placeholder={chosen.length === 0 ? "None" : ""}
            value={text}
            onChange={(event) => {
              setText(event.target.value);
              setOpen(true);
              setAt(event.target.value === "" ? undefined : 0);
            }}
            onMouseDown={() => setOpen(true)}
            onBlur={reset}
            onKeyDown={onKeyDown}
          />
        )}
        {open && (
          // Focus stays in the input, whose leaving closes this.
          <ul id={`${id}-list`} role="listbox" aria-label={label} onMouseDown={(event) => event.preventDefault()}>
            {matching.map(({ change }) => (
              <li
                key={change}
                id={`${id}-${change}`}
                ref={(item) => {
                  if (change === active?.change) {
                    item?.scrollIntoView({ block: "nearest" });
                  }
                }}
                role="option"
                aria-selected={change === active?.change}
                onClick={() => choose(change)}
              >
                {called(change)}
              </li>
            ))}
            {matching.length === 0 && <li className="none">Nothing to choose</li>}
          </ul>
        )}
      </div>
    </div>
  );
}

export function CreateDialog(props: {
  start: Place;
  called(change: ChangeId): string;
  onDone(made: { title: string; place: Place }): void;
  onClose(): void;
}) {
  const { start } = props;
  const { data: { open } = { open: [] }, error } = useQuery({
    queryKey: ["changes"],
    queryFn: () => host.call("changes", {}),
  });
  const [title, setTitle] = useState("");
  const [chosen, setChosen] = useState(start.kind === "childOf" ? start.parents : []);
  const [child, setChild] = useState(start.kind === "parentOf" ? start.child : undefined);
  const { settle, others } = parentage(open);
  const parents = child === undefined ? settle(chosen) : (open.find(({ change }) => change === child)?.parents ?? []);
  const titles = new Map(open.map(({ change, title }) => [change, title]));
  const called = (change: ChangeId) => titles.get(change) ?? props.called(change);
  return (
    <Dialog title="New change" onClose={props.onClose}>
      <form
        className="create"
        onSubmit={(event) => {
          event.preventDefault();
          const place: Place = child === undefined ? { kind: "childOf", parents } : { kind: "parentOf", child };
          props.onDone({ title: title.trim(), place });
        }}
      >
        <input
          autoFocus
          aria-label="Title"
          placeholder="Title"
          value={title}
          onChange={(event) => setTitle(event.target.value)}
        />
        <Picker
          label="Parents"
          chosen={parents}
          offered={child === undefined ? others(parents) : undefined}
          called={called}
          onChange={setChosen}
        />
        <Picker
          label="Child"
          chosen={child === undefined ? [] : [child]}
          offered={open.filter(({ change, parents }) => change !== child && parents.length > 0)}
          called={called}
          onChange={(chosen) => setChild(chosen.at(-1))}
        />
        {child !== undefined && <p className="note">Takes the parents of {called(child)}, and becomes its parent.</p>}
        {error !== null && <p className="failed">{error.message}</p>}
        <footer>
          <button type="button" onClick={props.onClose}>
            Cancel
          </button>
          <button className="primary" disabled={title.trim() === "" || parents.length === 0}>
            Create
          </button>
        </footer>
      </form>
    </Dialog>
  );
}
