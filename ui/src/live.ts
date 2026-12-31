/** Keeping what is shown up to date. */

import { type QueryClient, type QueryKey, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import type { ChangeId, Latest, Version } from "./api.generated";
import { host } from "./host";

/**
 * Fetch again what is shown of `keys`, or all of it, and the rest once it is. Diffs being read stay
 * as they are, for the reader to say when, but for those of uncommitted work, which is their own.
 */
export async function refresh(queries: QueryClient, keys: QueryKey[] = [[]]) {
  const all = keys.flatMap((queryKey) => {
    const read = ({ queryKey: [kind, , , view] }: { queryKey: QueryKey }) => kind === "diff" && view !== "workspace";
    return [
      queries.invalidateQueries({ queryKey, predicate: (query) => !read(query) }),
      queries.invalidateQueries({ queryKey, predicate: read, refetchType: "none" }),
    ];
  });
  await Promise.all(all);
}

/** How often to ask after one change, which little else moves. */
const ONE = 3000;

/** How often to ask after every change, which in a busy repository have always moved. */
const EVERY = 10_000;

/**
 * How `change`, or every change, now stands, asked for as long as the page is in view. Once that
 * is no longer the version that `shown` was read at, `keys` are fetched again.
 */
export function useLatest(
  change: ChangeId | null,
  shown: { data: { version: Version } | undefined; isError: boolean; isRefetchError: boolean },
  keys: QueryKey[],
) {
  const queries = useQueryClient();
  const latest = useQuery<Latest>({
    queryKey: ["latest", change],
    queryFn: () => host.call("latest", { change }),
    refetchInterval: change === null ? EVERY : ONE,
    refetchOnWindowFocus: "always",
  });
  const version = latest.data?.version;
  const moved = version !== undefined && shown.data !== undefined && version !== shown.data.version;
  // Whatever it failed for may have passed, as a server restarting does. With nothing to show
  // meanwhile, trying blanks the page, so then only once this is answered after failing too.
  const retry = shown.isRefetchError
    ? latest.dataUpdatedAt
    : shown.isError && latest.isSuccess && latest.errorUpdateCount > 0
      ? latest.errorUpdateCount
      : undefined;
  useEffect(() => {
    if (moved || retry !== undefined) {
      void refresh(queries, keys);
    }
    // `keys` are made afresh each time, but go by `change`.
  }, [queries, moved, version, retry, change]);
  return latest;
}
