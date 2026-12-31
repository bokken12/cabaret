/** What can be done on a page, each once: by key, from a menu, and in the list of keys. */

import { useEffect, useEffectEvent, useState } from "react";

export type Command = {
  /** Pressed one after another, as `KeyboardEvent.key` has each. */
  keys: string[];
  label: string;
  run(): void;
  /** Among what is done to a change, which menus offer. */
  onChange?: boolean;
  /** Among what the page's own menu offers. */
  onPage?: boolean;
};

const SHOWN: Record<string, string> = {
  ArrowDown: "↓",
  ArrowUp: "↑",
  Enter: "↵",
  Escape: "esc",
  PageDown: "pgdn",
  PageUp: "pgup",
};

export function Keys({ keys }: { keys: string[] }) {
  return (
    <span className="keys">
      {keys.map((key, at) => (
        <kbd key={at}>{SHOWN[key] ?? key}</kbd>
      ))}
    </span>
  );
}

const typing = (target: EventTarget | null) =>
  target instanceof HTMLElement && target.closest("input, textarea, select, dialog, [role=menu]") !== null;

/** Runs `commands` by their keys, giving back the keys pressed so far of one yet to be finished. */
export function useCommands(commands: Command[]): string[] {
  const [pressed, setPressed] = useState<string[]>([]);
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    const modifier = event.key === "Shift" || event.key === "Control" || event.key === "Alt" || event.key === "Meta";
    if (modifier || event.ctrlKey || event.metaKey || event.altKey || typing(event.composedPath()[0] ?? null)) {
      return;
    }
    // A focused button or link keeps the keys that press it.
    if (event.key === "Enter" && event.target instanceof HTMLElement && event.target.closest("button, a") !== null) {
      return;
    }
    if (event.key === "Backspace" && pressed.length > 0) {
      event.preventDefault();
      setPressed(pressed.slice(0, -1));
      return;
    }
    const keys = [...pressed, event.key];
    const starting = commands.filter((command) => keys.every((key, at) => command.keys[at] === key));
    const whole = starting.find((command) => command.keys.length === keys.length);
    if (whole !== undefined || starting.length > 0 || pressed.length > 0) {
      event.preventDefault();
    }
    setPressed(whole === undefined && starting.length > 0 ? keys : []);
    whole?.run();
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => onKey(event);
    addEventListener("keydown", listener);
    return () => removeEventListener("keydown", listener);
  }, []);
  return pressed;
}

/** What the keys that only lead to others are for, by all those pressed to get there. */
const GROUPS: Record<string, string> = { "! o": "Owners", "! p": "Parents", "! w": "Workspace", "! -": "Undo" };

/**
 * What may be pressed next, once a command's first keys have been: a reminder for whoever pauses
 * there, which those who know the rest never see.
 */
export function Pending({ pressed, commands }: { pressed: string[]; commands: Command[] }) {
  if (pressed.length === 0) {
    return null;
  }
  const next = new Map<string, string>();
  for (const { keys, label } of commands) {
    if (pressed.every((key, at) => keys[at] === key)) {
      const prefix = keys.slice(0, pressed.length + 1);
      next.set(prefix.at(-1)!, prefix.length === keys.length ? label : `${GROUPS[prefix.join(" ")]}…`);
    }
  }
  return (
    <div className="pending" role="status">
      <Keys keys={pressed} />
      <ul>
        {[...next].map(([key, label]) => (
          <li key={key}>
            <Keys keys={[key]} /> {label}
          </li>
        ))}
      </ul>
    </div>
  );
}
