import { infiniteQueryOptions, keepPreviousData, QueryClient, queryOptions } from "@tanstack/react-query";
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
export const taxesQuery = queryOptions({ queryKey: ["taxes"], queryFn: ({ signal }) => api.getTaxes(signal) });
export const modulesQuery = queryOptions({ queryKey: ["modules"], queryFn: ({ signal }) => api.listModules(signal) });
export const catalogQuery = queryOptions({
  queryKey: ["catalog"],
  queryFn: ({ signal }) => api.catalogMeta(signal),
  staleTime: 60_000,
});
export const categoriesQuery = queryOptions({ queryKey: ["categories"], queryFn: ({ signal }) => api.listCategories(signal) });
export const categoryQuery = (id: string) =>
  queryOptions({ queryKey: ["category", id], queryFn: ({ signal }) => api.getCategory({ id }, signal) });
export const pagesQuery = queryOptions({ queryKey: ["pages"], queryFn: ({ signal }) => api.listPages(signal) });
export const pageQuery = (id: string) =>
  queryOptions({ queryKey: ["page", id], queryFn: ({ signal }) => api.getPage({ id }, signal) });
export const menusQuery = (store: string) =>
  queryOptions({ queryKey: ["menus", store], queryFn: ({ signal }) => api.listMenus({ store }, signal) });
export const layoutsQuery = (store: string) =>
  queryOptions({ queryKey: ["layouts", store], queryFn: ({ signal }) => api.listLayouts({ store }, signal) });
export const layoutQuery = (at: { store: string; kind: api.PageKind; entity: string | null }) =>
  queryOptions({ queryKey: ["layout", at], queryFn: ({ signal }) => api.getLayout(at, signal) });
export const moduleBlocksQuery = (store: string) =>
  queryOptions({ queryKey: ["module-blocks", store], queryFn: ({ signal }) => api.moduleBlocks({ store }, signal) });
export const themesQuery = queryOptions({ queryKey: ["themes"], queryFn: ({ signal }) => api.listThemes(signal) });
export const storeThemeQuery = (store: string, theme: string | null) =>
  queryOptions({
    queryKey: ["store-theme", store, theme],
    queryFn: ({ signal }) => api.storeTheme({ store, theme: theme ?? undefined }, signal),
  });
export const themeFilesQuery = (code: string) =>
  queryOptions({ queryKey: ["theme-files", code], queryFn: ({ signal }) => api.themeFiles({ code }, signal) });
export const themeFileQuery = (code: string, path: string) =>
  queryOptions({ queryKey: ["theme-file", code, path], queryFn: ({ signal }) => api.themeFile({ code, path }, signal) });
export const wordsQuery = (store: string, locale: string) =>
  queryOptions({ queryKey: ["words", store, locale], queryFn: ({ signal }) => api.getWords({ store, locale }, signal) });
export const brandsQuery = queryOptions({ queryKey: ["brands"], queryFn: ({ signal }) => api.listBrands(signal) });
export const brandQuery = (id: string) =>
  queryOptions({ queryKey: ["brand", id], queryFn: ({ signal }) => api.getBrand({ id }, signal) });
export type StockAsked = NonNullable<Parameters<typeof api.listStock>[0]>;
export const stockQuery = (asked: StockAsked) =>
  queryOptions({
    queryKey: ["stock", asked],
    queryFn: ({ signal }) => api.listStock(asked, signal),
    placeholderData: keepPreviousData,
  });
export const movementsQuery = (id: string) =>
  queryOptions({ queryKey: ["movements", id], queryFn: ({ signal }) => api.listMovements({ id }, signal) });
export const promotionsQuery = queryOptions({ queryKey: ["promotions"], queryFn: ({ signal }) => api.listPromotions(signal) });
export const promotionQuery = (id: string) =>
  queryOptions({ queryKey: ["promotion", id], queryFn: ({ signal }) => api.getPromotion({ id }, signal) });
/** Names of ways of delivery in all stores. */
export const shippingNamesQuery = queryOptions({
  queryKey: ["shipping-methods"],
  queryFn: ({ signal }) => api.listShippingMethods(signal),
});
export type OrdersAsked = NonNullable<Parameters<typeof api.listOrders>[0]>;
/** New ones come while the page is open, and it is often open the whole day. */
export const ordersQuery = (asked: OrdersAsked) =>
  queryOptions({
    queryKey: ["orders", asked],
    queryFn: ({ signal }) => api.listOrders(asked, signal),
    placeholderData: keepPreviousData,
    refetchInterval: 60_000,
  });
export const orderQuery = (id: string) =>
  queryOptions({
    queryKey: ["order", id],
    queryFn: ({ signal }) => api.getOrder({ id }, signal),
    // A letter goes a moment after the step that it is about, and the history says whether it has gone.
    refetchInterval({ state: { data } }) {
      const last = data?.events[0]?.at;
      if (last && Date.now() - Date.parse(last) < 15_000) return 2_000;
      return data && isWaiting(data) ? 10_000 : 60_000;
    },
  });
/** The customer or a payment system is busy with the money, and the answer comes by itself. */
export const isWaiting = (o: Pick<api.OrderView, "state" | "awaits_money" | "payments">): boolean =>
  (o.awaits_money && o.state === "open") || o.payments.some((p) => p.operations.some((x) => x.state === "pending"));
export const paymentProvidersQuery = (store: string) =>
  queryOptions({
    queryKey: ["payment-providers", store],
    queryFn: ({ signal }) => api.listPaymentProviders({ id: store }, signal),
  });
export const sellingQuery = (store: string) =>
  queryOptions({ queryKey: ["selling", store], queryFn: ({ signal }) => api.getSelling({ id: store }, signal) });
export const mailQuery = (store: string | null) =>
  queryOptions({ queryKey: ["mail", store], queryFn: ({ signal }) => api.getMail({ store }, signal) });
export const optionsQuery = queryOptions({ queryKey: ["options"], queryFn: ({ signal }) => api.listOptions(signal) });
export const attributesQuery = queryOptions({ queryKey: ["attributes"], queryFn: ({ signal }) => api.listAttributes(signal) });
export const productQuery = (id: string) =>
  queryOptions({ queryKey: ["product", id], queryFn: ({ signal }) => api.getProduct({ id }, signal) });
export type ProductsAsked = NonNullable<Parameters<typeof api.listProducts>[0]>;
export const productsQuery = (asked: ProductsAsked) =>
  queryOptions({
    queryKey: ["products", asked],
    queryFn: ({ signal }) => api.listProducts(asked, signal),
    // The old page stays until the new one comes: a list that blinks on every letter of the search cannot be read.
    placeholderData: keepPreviousData,
  });
export const importsQuery = queryOptions({ queryKey: ["imports"], queryFn: ({ signal }) => api.listImports(signal) });
/** Updates by itself while the work goes on. */
export const importQuery = (id: string) =>
  queryOptions({
    queryKey: ["import", id],
    queryFn: ({ signal }) => api.getImport({ id }, signal),
    refetchInterval: (q) => (q.state.data?.state === "running" ? 1_000 : false),
  });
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
/** `count` is how many there are now: with every new one the list is read again. */
export const importMistakesQuery = (id: string, count: number) =>
  infiniteQueryOptions({
    queryKey: ["import-mistakes", id, count],
    placeholderData: keepPreviousData,
    queryFn: ({ pageParam, signal }) => api.importRows({ id, errors: true, after: pageParam }, signal),
    initialPageParam: 0,
    getNextPageParam: (page) => (page.length < 100 ? undefined : page.at(-1)?.line),
    select: (d) => d.pages.flat(),
  });
