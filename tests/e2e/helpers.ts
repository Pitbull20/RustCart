import { createHmac } from "node:crypto";
import { readFileSync } from "node:fs";
import { AxeBuilder } from "@axe-core/playwright";
import { type BrowserContext, expect, type Page } from "@playwright/test";
import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";

function env(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is not set, see playwright.config.ts`);
  return value;
}
export const ownerLink = () => env("OWNER_LINK");
/** Pictures, traces and the session of the owner for `screens.spec.ts`. */
export const OUT = process.env.OUT ?? "results";
export const SESSION = `${OUT}/session.json`;
export const module = (file: string) => `${env("MODULES")}/${file}`;

export const OWNER = { name: "Олена Коваль", email: "olena@example.com", password: "kavun-traktor-37-more" };
export const MANAGER = { name: "Тарас Бондар", email: "taras@example.com", password: "lypa-vikno-82-kava" };

/** What an authenticator app would show. `ahead` is for a code that has not been used yet: each works once. */
export function totp(secret: string, ahead = 0): string {
  const abc = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  const bits = [...secret].map((c) => abc.indexOf(c).toString(2).padStart(5, "0")).join("");
  const key = Buffer.from((bits.match(/.{8}/g) ?? []).map((b) => Number.parseInt(b, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000) + ahead));
  const mac = createHmac("sha1", key).update(counter).digest();
  const at = (mac.at(-1) ?? 0) & 15;
  return String((mac.readUInt32BE(at) & 0x7fffffff) % 1_000_000).padStart(6, "0");
}

/** Collects everything that a developer would see in red. Refusals of the server are not mistakes of the page. */
export function watch(context: BrowserContext): string[] {
  const errors: string[] = [];
  context.on("weberror", (e) => {
    // A page that leads further at once leaves before the browser has finished showing it. Nobody sees or misses that.
    if (!`${e.error()}`.includes("Transition was")) errors.push(`${e.error()}`);
  });
  context.on("console", (m) => {
    if (m.type() === "error" && !m.text().startsWith("Failed to load resource")) errors.push(m.text());
  });
  return errors;
}

export async function signIn(page: Page, who: { email: string; password: string }) {
  await page.getByLabel("Електронна пошта").fill(who.email);
  await page.getByLabel("Пароль", { exact: true }).fill(who.password);
  await page.getByRole("button", { name: "Увійти", exact: true }).click();
}

/**
 * Waits for a note about what has just been done, and closes it. A note stays for some seconds, and an old one with the
 * same words would say that the next thing is done too, before it really is.
 */
export async function noted(page: Page, text: string) {
  const notes = page.locator("[aria-live=polite] > div").filter({ hasText: text });
  await expect(notes.last()).toBeVisible();
  // Not a real click: the focus has to stay where it was.
  await notes.evaluateAll((all) => {
    for (const note of all) note.querySelector("button")?.click();
  });
  await expect(notes).toHaveCount(0);
}

/** The page has drawn what it was waiting for. */
export async function settled(page: Page) {
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(page.getByRole("status", { name: "Завантаження…" })).toHaveCount(0);
  // Colours in the middle of an animation confuse the check of contrast.
  await page.evaluate(() =>
    Promise.allSettled(
      document
        .getAnimations()
        .filter((a) => a.effect?.getTiming().iterations === 1)
        .map((a) => a.finished),
    ),
  );
}

/** `within`: only a part of the page, for a menu that lies over the rest. What is under it cannot be pressed anyway. */
export async function accessible(page: Page, what: string, within?: string) {
  const axe = new AxeBuilder({ page });
  const { violations } = await (within ? axe.include(within) : axe)
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"])
    .analyze();
  const found = violations.map(
    (v) => `${v.id}: ${v.nodes.map((n) => `${n.target.join(" ")} — ${n.failureSummary}`).join("\n    ")}`,
  );
  expect(found, what).toEqual([]);
}
export async function fits(page: Page, what: string) {
  const extra = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(extra, `${what} scrolls sideways by ${extra}px`).toBeLessThanOrEqual(0);
}

/** Another version of a package: new manifest, new settings, the same code. */
export function repack(file: string, change: { manifest?: (text: string) => string; schema?: object }): Buffer {
  const files = unzipSync(readFileSync(module(file)));
  const manifest = files["module.toml"];
  if (!manifest) throw new Error("no module.toml");
  if (change.manifest) files["module.toml"] = strToU8(change.manifest(strFromU8(manifest)));
  if (change.schema) files["settings.schema.json"] = strToU8(JSON.stringify(change.schema));
  return Buffer.from(zipSync(files));
}
