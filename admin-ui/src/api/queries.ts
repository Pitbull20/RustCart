import { infiniteQueryOptions, QueryClient, queryOptions } from "@tanstack/react-query";
import * as api from "./client.gen";
import { ApiError } from "./http";

export const createQueries = () =>
  new QueryClient({
    defaultOptions: {
      queries: {
        staleTime: 10_000,
        // The shop may live in a local network without the internet, so what the browser thinks of the connection is no reason to wait.
        networkMode: "always",
        // Repeating helps only when the server is not there; a refusal will not change.
        retry: (count, e) => count < 2 && e instanceof ApiError && (e.status === 0 || e.status >= 502),
      },
    },
  });

export const meQuery = queryOptions({ queryKey: ["me"], queryFn: ({ signal }) => api.me(signal), staleTime: 60_000 });
export const staffQuery = queryOptions({ queryKey: ["staff"], queryFn: ({ signal }) => api.listStaff(signal) });
export const rolesQuery = queryOptions({ queryKey: ["roles"], queryFn: ({ signal }) => api.listRoles(signal) });
export const permissionsQuery = queryOptions({ queryKey: ["permissions"], queryFn: ({ signal }) => api.listPermissions(signal) });
export const apiClientsQuery = queryOptions({ queryKey: ["api-clients"], queryFn: ({ signal }) => api.listApiClients(signal) });
export const storesQuery = queryOptions({ queryKey: ["stores"], queryFn: ({ signal }) => api.listStores(signal) });
export const modulesQuery = queryOptions({ queryKey: ["modules"], queryFn: ({ signal }) => api.listModules(signal) });
export const settingsQuery = (namespace: string) =>
  queryOptions({ queryKey: ["settings", namespace], queryFn: ({ signal }) => api.getSettings({ namespace }, signal) });
export const moduleSettingsQuery = (id: string, store: string | null) =>
  queryOptions({ queryKey: ["module-settings", id, store], queryFn: ({ signal }) => api.moduleSettings({ id, store }, signal) });
/** Updates by itself while the page is open. */
export const healthQuery = queryOptions({
  queryKey: ["health"],
  queryFn: ({ signal }) => api.health(signal),
  refetchInterval: 5_000,
  staleTime: 0,
});

/** Lists that only grow: the next page starts after the last record of the previous one. A short page is the last one. */
const feed = <T extends { id: string }>(
  key: unknown[],
  size: number,
  read: (before: string | undefined, s: AbortSignal) => Promise<T[]>,
) =>
  infiniteQueryOptions({
    queryKey: key,
    queryFn: ({ pageParam, signal }) => read(pageParam, signal),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => (page.length < size ? undefined : page.at(-1)?.id),
    select: (d) => d.pages.flat(),
  });
export const mediaQuery = feed(["media"], 60, (before, s) => api.listMedia({ before }, s));
export const auditQuery = (target?: { kind: string; id: string }) =>
  feed(["audit", target], 50, (before, s) => api.listAudit({ before, target_kind: target?.kind, target_id: target?.id }, s));
export const moduleLogQuery = (id: string) => feed(["module-log", id], 100, (before, s) => api.moduleLog({ id, before }, s));
