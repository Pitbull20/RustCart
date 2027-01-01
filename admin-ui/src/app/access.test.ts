import { describe, expect, it } from "vitest";
import type { Profile } from "../api/client.gen";
import { allows, allowsIn, opens } from "./access";

const of = (everywhere: string[], by_store: Record<string, string[]> = {}): Profile => ({
  state: "signed_in",
  mfa: false,
  permissions: [...everywhere, ...Object.values(by_store).flat()],
  everywhere,
  by_store,
});

describe("rights", () => {
  const seller = of([], { kyiv: ["store.read", "order.read", "order.write", "setting.read"], lviv: ["order.read"] });
  it("in one store do not reach into another", () => {
    expect(allowsIn(seller, "kyiv", "order.write")).toBe(true);
    expect(allowsIn(seller, "lviv", "order.write")).toBe(false);
    expect(allowsIn(of(["*"]), "lviv", "order.write")).toBe(true);
    expect(allowsIn(of([], { kyiv: ["*"] }), "kyiv", "payment.write")).toBe(true);
  });
  it("show only what there is something to do in", () => {
    expect(allows(seller, "order.read")).toBe(true);
    expect(opens(seller, { needs: "setting.read" })).toBe(false);
    expect(opens(seller, { needs: "setting.read", byStore: true })).toBe(true);
    // Without stores there is nothing to choose from.
    expect(opens(of([], { kyiv: ["setting.read"] }), { needs: "setting.read", byStore: true })).toBe(false);
  });
});
