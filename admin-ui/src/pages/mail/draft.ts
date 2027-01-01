import type { MailInput, MailView } from "../../api/client.gen";

export const SECURITIES = ["tls", "starttls", "none"] as const;
export type Security = (typeof SECURITIES)[number];
/** What the server uses if nobody has written another one. */
export const USUAL: Record<Security, number> = { tls: 465, starttls: 587, none: 25 };

export interface MailDraft {
  /** For a store: a server of its own, and not the common one. */
  own: boolean;
  host: string;
  security: Security;
  port: string;
  user: string;
  /** `undefined` leaves the one that is there, `null` forgets it. */
  password: string | null | undefined;
  from: string;
  notify: string;
}
export function readMail(v: MailView): MailDraft {
  const { host = "", port, security, user = "", from = "", notify = "" } = v.own;
  return {
    own: !v.common || !!host,
    host,
    security: SECURITIES.find((s) => s === security) ?? "tls",
    port: port ? String(port) : "",
    user,
    password: undefined,
    from,
    notify,
  };
}
export function mailOf(d: MailDraft): { mail: MailInput; password: string | null } {
  const [host, from, notify] = [d.own ? d.host.trim() : "", d.from.trim(), d.notify.trim()];
  const mail = host
    ? { host, port: Number(d.port) || null, security: d.security, user: d.user.trim(), from, notify }
    : { host, port: null, security: "", user: "", from, notify };
  // Nothing at all means that it stays, and an empty one that it goes away.
  return { mail, password: d.password === undefined ? null : (d.password ?? "") };
}
/** The password that is kept is for this server and this login only, and is not sent anywhere else. */
export function needsPassword(d: MailDraft, v: MailView): boolean {
  const { mail } = mailOf(d);
  const was = v.own;
  const moved = (["host", "port", "security", "user"] as const).some((k) => (mail[k] || "") !== (was[k] || ""));
  return v.has_password && moved && !!mail.host && !!mail.user;
}
export const isPort = (typed: string) => !typed.trim() || (/^\d{1,5}$/.test(typed.trim()) && +typed >= 1 && +typed <= 65535);
