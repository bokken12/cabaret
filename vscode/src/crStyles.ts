import { type PlacedCr } from "@cabaret/node";

/** How a `CR` is painted: as it stands to the reader, or as already in the change's base, so its parent's to resolve. */
export type CrStyle = PlacedCr["standing"] | "inherited";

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
