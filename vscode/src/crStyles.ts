import { type PlacedCr } from "@cabaret/node";

/**
 * How a `CR` stands to the reader: asking them or another to act within the change, put off until
 * later, or already in the change's base, so its parent's to resolve.
 */
export type CrStyle = "yours" | "others" | "later" | "inherited";

export function crStyle({ kind, asksYou }: PlacedCr, inherited: boolean): CrStyle {
  if (inherited) {
    return "inherited";
  }
  return kind !== "now" ? "later" : asksYou ? "yours" : "others";
}

/**
 * Tells which `CR`s of one file the change did not add. What it adds is known only of what is
 * saved, so one in unsaved text is inherited when it reads as one inherited there did.
 */
export class Inheritance {
  private added: ReadonlySet<number> = new Set();
  private texts: ReadonlySet<string> = new Set();

  /** `crs` are all those of the file as saved, of which the change adds those on the lines `added`. */
  save(crs: readonly PlacedCr[], added: ReadonlySet<number>): void {
    this.added = added;
    this.texts = new Set(crs.filter(({ line }) => !added.has(line)).map(({ text }) => text));
  }

  /** Whether `cr`, of the file as it was last saved or not, is inherited. */
  has({ line, text }: PlacedCr, saved: boolean): boolean {
    return saved ? !this.added.has(line) : this.texts.has(text);
  }
}
