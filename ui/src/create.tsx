/** Making a change, on some and under others. */

import { useQuery } from "@tanstack/react-query";
import { type KeyboardEvent, useId, useState } from "react";

import type { ChangeId, OpenChange } from "./api.generated";
import { host } from "./host";
import { Dialog } from "./overlays";

/** What to start a new change from: those it is to go on, or those it is to go under. */
export type Start = { on: ChangeId[] } | { under: ChangeId[] };

/** `from` and all that is reached from it by `next`. */
function reach(from: ChangeId[], next: (change: ChangeId) => ChangeId[]): Set<ChangeId> {
  const reached = new Set(from);
  // A set goes on to those added to it on the way.
  for (const change of reached) {
    next(change).forEach((each) => reached.add(each));
  }
  return reached;
}

export function placing(open: OpenChange[]) {
  const parents = new Map(open.map(({ change, parents }) => [change, parents]));
  const parentsOf = (change: ChangeId) => parents.get(change) ?? [];
  const childrenOf = (of: ChangeId) => open.filter(({ parents }) => parents.includes(of)).map(({ change }) => change);
  const above = (from: ChangeId[]) => reach(from, childrenOf);
  const below = (from: ChangeId[]) => reach(from, parentsOf);
  /** Those of `changes` that `reached` from no other gets to. */
  const outermost = (changes: ChangeId[], reached: typeof above) =>
    changes.filter((change) => !changes.some((other) => other !== change && reached([other]).has(change)));
  return {
    /** `parents` without any that another of them is on, to be landed into by way of it. */
    parents: (parents: ChangeId[]) => outermost(parents, below),
    /** `children` without any on another of them. */
    children: (children: ChangeId[]) => outermost(children, above),
    /** What else a change on `parents` and under `children` could be on. */
    otherParents(parents: ChangeId[], children: ChangeId[]): OpenChange[] {
      const not = above(children).union(below(parents));
      return open.filter(({ change }) => !not.has(change));
    },
    otherChildren(parents: ChangeId[], children: ChangeId[]): OpenChange[] {
      const not = below(parents).union(above(children));
      return open.filter(({ change }) => !not.has(change));
    },
    /** What `children` are on now, for a change to go between. */
    between: (children: ChangeId[]) => outermost([...new Set(children.flatMap(parentsOf))], below),
  };
}

function Picker(props: {
  label: string;
  chosen: ChangeId[];
  offered: OpenChange[];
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
  const matching = offered.filter(({ change, title }) => {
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
      <div className="picker">
        {chosen.map((change) => (
          <span key={change} className="chip">
            <span>{called(change)}</span>
            <button
              type="button"
              tabIndex={-1}
              aria-label={`Remove ${called(change)}`}
              onClick={() => onChange(chosen.filter((each) => each !== change))}
            >
              ×
            </button>
          </span>
        ))}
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
  start: Start;
  trunk: ChangeId;
  called(change: ChangeId): string;
  onDone(made: { title: string; parents: ChangeId[]; children: ChangeId[] }): void;
  onClose(): void;
}) {
  const { start, trunk } = props;
  const { data: open, error } = useQuery({ queryKey: ["changes"], queryFn: () => host.call("changes", {}) });
  const [title, setTitle] = useState("");
  const [under, setUnder] = useState("under" in start ? start.under : []);
  // Until chosen, they follow from the children.
  const [picked, setPicked] = useState("on" in start ? start.on : undefined);
  const places = placing(open ?? []);
  const children = places.children(under);
  const parents =
    picked !== undefined ? places.parents(picked) : children.length === 0 ? [trunk] : places.between(children);
  const titles = new Map(open?.map(({ change, title }) => [change, title]));
  const called = (change: ChangeId) => titles.get(change) ?? props.called(change);
  return (
    <Dialog title="New change" onClose={props.onClose}>
      <form
        className="create"
        onSubmit={(event) => {
          event.preventDefault();
          props.onDone({ title: title.trim(), parents, children });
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
          offered={places.otherParents(parents, children)}
          called={called}
          onChange={setPicked}
        />
        <Picker
          label="Children"
          chosen={children}
          offered={places.otherChildren(picked === undefined ? [] : parents, children)}
          called={called}
          onChange={setUnder}
        />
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
