import { expect, test } from "vitest";
import type { MailView } from "../../api/client.gen";
import { isPort, mailOf, needsPassword, readMail } from "./draft";

const own = { host: "smtp.example.com", port: 587, security: "starttls", user: "shop", from: "shop@example.com", notify: "" };
const view = (change: Partial<MailView> = {}): MailView => ({ own, has_password: true, ready: true, version: 1, ...change });

test("the mail comes back as it was, and the password stays", () => {
  expect(mailOf(readMail(view()))).toEqual({ mail: own, password: null });
  expect(mailOf({ ...readMail(view()), password: null }).password).toBe("");
  expect(mailOf({ ...readMail(view()), password: " x " }).password).toBe(" x ");
});
test("without a server of its own a store keeps only addresses", () => {
  const d = readMail(view({ own: { ...own, host: "" }, common: own }));
  expect(d.own).toBe(false);
  expect(mailOf({ ...d, host: "typed-before.example.com" }).mail).toMatchObject({
    host: "",
    port: null,
    user: "",
    from: own.from,
  });
  // The common settings have nobody to look up to.
  expect(readMail(view({ own: {} })).own).toBe(true);
});
test("a kept password is not for another server", () => {
  const d = readMail(view());
  expect(needsPassword(d, view())).toBe(false);
  expect(needsPassword({ ...d, notify: "a@b.c" }, view())).toBe(false);
  expect(needsPassword({ ...d, host: "smtp.evil.example" }, view())).toBe(true);
  expect(needsPassword({ ...d, security: "none" }, view())).toBe(true);
  expect(needsPassword({ ...d, host: "smtp.evil.example" }, view({ has_password: false }))).toBe(false);
  expect(needsPassword({ ...d, host: "smtp.evil.example", user: "" }, view())).toBe(false);
});
test("a port is a number", () => {
  expect(["", "25", "65535", "0", "65536", "x"].map(isPort)).toEqual([true, true, true, false, false, false]);
});
