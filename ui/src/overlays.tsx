/** What the UI puts over a page: dialogs, menus, and word of what was done. */

import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";

import type { Refused } from "./api.generated";
import { type Command, Keys } from "./commands";

/** A dialog over everything, there until closed. */
export function Dialog({ title, onClose, children }: { title: string; onClose(): void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return (
    <dialog
      ref={ref}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onMouseDown={(event) => event.target === ref.current && onClose()}
    >
      <div className="dialog">
        <h2>{title}</h2>
        {children}
      </div>
    </dialog>
  );
}

/** Asks for a line of text. */
export function Prompt(props: {
  title: string;
  note: string;
  confirm: string;
  onDone(text: string): void;
  onClose(): void;
}) {
  const [text, setText] = useState("");
  return (
    <Dialog title={props.title} onClose={props.onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          props.onDone(text.trim());
        }}
      >
        <input autoFocus aria-label={props.title} value={text} onChange={(event) => setText(event.target.value)} />
        <p className="note">{props.note}</p>
        <footer>
          <button type="button" onClick={props.onClose}>
            Cancel
          </button>
          <button className="primary" disabled={text.trim() === ""}>
            {props.confirm}
          </button>
        </footer>
      </form>
    </Dialog>
  );
}

/** Asks whether to go ahead with what safeguards refused. */
export function Refusal(props: { refused: Refused; onProceed(): void; onClose(): void }) {
  const { command, safeguards } = props.refused;
  return (
    <Dialog title={`${command}?`} onClose={props.onClose}>
      <ul className="reasons">
        {safeguards.map(({ kind, why }) => (
          <li key={kind}>{why.charAt(0).toUpperCase() + why.slice(1)}</li>
        ))}
      </ul>
      <footer>
        <button autoFocus onClick={props.onClose}>
          Cancel
        </button>
        <button className="danger" onClick={props.onProceed}>
          Proceed anyway
        </button>
      </footer>
    </Dialog>
  );
}

export function Help({ commands, onClose }: { commands: Command[]; onClose(): void }) {
  const list = (some: Command[]) => (
    <dl>
      {some.map(({ keys, label }) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>
            <Keys keys={keys} />
          </dd>
        </div>
      ))}
    </dl>
  );
  return (
    <Dialog title="Keys" onClose={onClose}>
      <div className="help">
        {list(commands.filter(({ onChange }) => !onChange))}
        {list(commands.filter(({ onChange }) => onChange))}
      </div>
    </Dialog>
  );
}

export type Point = { x: number; y: number };

export function Menu({
  at,
  title,
  commands,
  onClose,
}: {
  at: Point;
  title: string;
  commands: Command[];
  onClose(): void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState(at);
  // Kept within the window, once it is known how big it is.
  useLayoutEffect(() => {
    const { width, height } = ref.current!.getBoundingClientRect();
    setPlace({
      x: Math.max(4, Math.min(at.x, innerWidth - width - 4)),
      y: Math.max(4, Math.min(at.y, innerHeight - height - 4)),
    });
    ref.current!.querySelector("button")?.focus();
  }, [at]);
  useEffect(() => {
    const away = (event: Event) => {
      if (!(event.target instanceof Node && ref.current?.contains(event.target))) {
        onClose();
      }
    };
    addEventListener("mousedown", away);
    addEventListener("blur", onClose);
    addEventListener("scroll", onClose, true);
    return () => {
      removeEventListener("mousedown", away);
      removeEventListener("blur", onClose);
      removeEventListener("scroll", onClose, true);
    };
  }, [onClose]);
  const step = (by: number) => {
    const items = [...ref.current!.querySelectorAll("button")];
    const now = items.indexOf(document.activeElement as HTMLButtonElement);
    items[(now + by + items.length) % items.length]?.focus();
  };
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={title}
      style={{ left: place.x, top: place.y }}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          onClose();
        } else if (event.key === "ArrowDown" || event.key === "j") {
          step(1);
        } else if (event.key === "ArrowUp" || event.key === "k") {
          step(-1);
        } else {
          return;
        }
        event.preventDefault();
      }}
    >
      <header>{title}</header>
      {commands.map(({ keys, label, run }) => (
        <button
          key={label}
          role="menuitem"
          onMouseEnter={(event) => event.currentTarget.focus()}
          onClick={() => {
            onClose();
            run();
          }}
        >
          {label} <Keys keys={keys} />
        </button>
      ))}
    </div>
  );
}

export type Notice = { text: string; failed: boolean };

/** What was last done, there for a while, or how it failed, there until dismissed. */
export function Toast({ notice, onClose }: { notice: Notice; onClose(): void }) {
  useEffect(() => {
    if (!notice.failed) {
      const timer = setTimeout(onClose, 5000);
      return () => clearTimeout(timer);
    }
  }, [notice, onClose]);
  return (
    <div className={notice.failed ? "toast failed" : "toast"} role={notice.failed ? "alert" : "status"}>
      <span>{notice.text}</span>
      <button aria-label="Dismiss" onClick={onClose}>
        ×
      </button>
    </div>
  );
}
