import { createContext, useContext } from "react";
import type { Profile } from "../api/client.gen";

/** The signed-in person. */
export const MeContext = createContext<Profile | null>(null);
export function useMe(): Profile {
  const me = useContext(MeContext);
  if (!me) throw new Error("nobody is signed in");
  return me;
}

const has = (rights: string[], permission: string) => rights.includes("*") || rights.includes(permission);
/** The server filters these by itself, so they are useful even if they cover only some of the stores. */
const FILTERED = ["store.read", "order.read"];

/** Decides only what to show; the server checks every request anyway. */
export const allows = (me: Profile, permission: string) =>
  has(FILTERED.includes(permission) ? me.permissions : me.everywhere, permission);

export function useCan(): (permission: string) => boolean {
  const me = useMe();
  return (permission) => allows(me, permission);
}
export const allowsIn = (me: Profile, store: string, permission: string) =>
  has(me.everywhere, permission) || has(me.by_store[store] ?? [], permission);
/** For what belongs to one store. */
export function useCanIn(): (store: string, permission: string) => boolean {
  const me = useMe();
  return (store, permission) => allowsIn(me, store, permission);
}

/** Whether a section is shown. One that is about a store at a time is useful to whoever works in one of them. */
export const opens = (me: Profile, section: { needs: string; byStore?: boolean }) =>
  allows(me, section.needs) || (!!section.byStore && has(me.permissions, section.needs) && allows(me, "store.read"));
