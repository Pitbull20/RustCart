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
const FILTERED = ["store.read"];

/** Decides only what to show; the server checks every request anyway. */
export const allows = (me: Profile, permission: string) =>
  has(FILTERED.includes(permission) ? me.permissions : me.everywhere, permission);

export function useCan(): (permission: string) => boolean {
  const me = useMe();
  return (permission) => allows(me, permission);
}
/** For the page of one store. Which stores the right covers is not known here, so a refusal is still possible. */
export function useCanSomewhere(permission: string): boolean {
  return has(useMe().permissions, permission);
}
