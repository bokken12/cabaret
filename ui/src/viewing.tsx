/** Seeing everything as someone else does, which changes nothing. */

import { type QueryClient } from "@tanstack/react-query";
import { createContext, type ReactNode, useContext, useState } from "react";

import type { Identity } from "./api.generated";
import { host } from "./host";

type Viewing = {
  /** Whom it is seen as, when that is not whoever is looking. */
  as: Identity | null;
  /** See it as someone, or as oneself again. */
  viewAs(who: Identity | null): void;
};

const Context = createContext<Viewing | undefined>(undefined);

export const useViewing = (): Viewing => useContext(Context)!;

/** `children`, made anew for each viewer, as nothing one was shown is known of another. */
export function Viewed({ queries, children }: { queries: QueryClient; children(as: Identity | null): ReactNode }) {
  const [as, setAs] = useState(host.viewing);
  const viewAs = (who: Identity | null) => {
    host.viewAs(who);
    queries.clear();
    setAs(who);
  };
  return <Context value={{ as, viewAs }}>{children(as)}</Context>;
}
