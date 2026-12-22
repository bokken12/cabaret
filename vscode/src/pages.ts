import { type Cabaret, type ChangedFile, type ChangeId, type Route } from "@cabaret/node";

import { type Destination, openFile } from "./routes.js";

/** The page the user is on, and what on it a command is to act on. */
export interface ActivePage {
  readonly route: Route;
  /** Whether several rows are selected, rather than the cursor only resting on one. */
  readonly selecting: boolean;
  /** The change it is about: on the home page the one under the cursor. */
  change(): ChangeId | undefined;
  /**
   * The changes selected on the home page, top down, skipping those shown as context and refusing
   * none; undefined where nothing is selected.
   */
  selectedChanges(): ChangeId[] | undefined;
  /** The files selected on a view's page, or under the cursor; refuses none. */
  selectedFiles(): Promise<ChangedFile[]>;
  /** Go where the cursor leads. */
  follow(cabaret: Cabaret): Promise<void>;
  /** Move the cursor to `change`, if the page shows it. */
  reveal(change: ChangeId): boolean;
}

/** How pages are shown. */
export interface Pages {
  active(): ActivePage | undefined;
  /** Re-render `route` from the repository and show it. */
  open(route: Route): Promise<void>;
  /** Re-render every open page, as the repository may have changed underneath them. */
  refreshOpen(): Promise<void>;
}

export async function show(pages: Pages, destination: Destination): Promise<void> {
  await (destination.kind === "file" ? openFile(destination) : pages.open(destination));
}
