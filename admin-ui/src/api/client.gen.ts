// Generated from openapi.json by `npm run generate`. Do not edit.
import { send } from "./http";

export interface ApiClientView {
  created_at: Time;
  /** Name of the person who made the key. It keeps working after they have left, because the integration needs it. */
  created_by?: string | null;
  /** That person can no longer sign in, but may have a copy of the key. */
  creator_left: boolean;
  expires_at?: Time | null;
  id: string;
  key_prefix: string;
  last_used_at?: Time | null;
  name: string;
  permissions: string[];
  revoked_at?: Time | null;
  store_id?: string | null;
}

export interface ApiKey {
  id: string;
  /** Shown once. */
  key: string;
}

/** One thing the module asks for. */
export interface Asked {
  /** Already allowed for the installed version. */
  granted: boolean;
  /** `net:example.com`, `db`, `customers.pii`… */
  key: string;
  /** The author's explanation, if any. */
  reason?: string | null;
}

export interface AuditRecord {
  action: string;
  actor_id?: string | null;
  actor_kind: string;
  /** The person's name, if a person did it. */
  actor_name?: string | null;
  at: Time;
  diff?: Record<string, unknown> | null;
  id: string;
  ip?: string | null;
  target_id?: string | null;
  target_kind?: string | null;
}

export interface BackupView {
  bytes?: number | null;
  error?: string | null;
  started_at: Time;
  status: string;
  verified_at?: Time | null;
}

export interface ChangePassword {
  new: string;
  old: string;
}

export interface Code {
  code: string;
}

export interface Created {
  id: string;
}

export interface EnableTotp {
  code: string;
  offer: string;
}

export interface Erase {
  /** The id of the module, typed by hand. */
  confirm: string;
}

/** A job or a delivery that ran out of attempts and waits for a person. */
export interface Failed {
  at?: Time | null;
  attempts: number;
  error?: string | null;
  /** Pass it to `retry`. */
  id: string;
  what: string;
}

export interface Health {
  events_waiting: number;
  failed: Failed[];
  jobs_waiting: number;
  last_backup?: BackupView | null;
  modules: ModuleState[];
  /** Age of the oldest job that should have started already, in seconds. Growing means no worker is running. */
  oldest_wait: number;
  schedules: ScheduleView[];
}

/** Shown to the owner before anything is installed. */
export interface Inspection {
  asks: Asked[];
  installed_version?: string | null;
  manifest: Record<string, unknown>;
  /** Reasons why it cannot be installed. */
  problems: Obstacle[];
  signed: boolean;
}

export interface Invite {
  email: string;
  grants: RoleGrant[];
  name: string;
}

export interface Invited {
  id: string;
  /** Send it to the person. Works once, for three days. */
  link: string;
}

/** The token goes in the body, not in the address: addresses end up in logs. */
export interface Link {
  token: string;
}

/** What the link is for, or an error if it is used up or expired. */
export interface LinkInfo {
  email?: string | null;
  /** `setup`, `invite` or `password_reset`. */
  kind: string;
  name?: string | null;
}

export interface LogView {
  at: Time;
  fields: Record<string, unknown>;
  id: string;
  level: string;
  message: string;
}

export interface MediaLink {
  url: string;
}

export interface MediaView {
  bytes: number;
  created_at: Time;
  id: string;
  kind: string;
  mime: string;
  original_name: string;
  visibility: string;
}

export interface ModuleState {
  id: string;
  last_error?: string | null;
  state: string;
}

export interface ModuleView {
  id: string;
  last_error?: string | null;
  manifest: Record<string, unknown>;
  /** There is a version to go back to. */
  previous_version?: string | null;
  settings_schema?: Record<string, unknown> | null;
  signed: boolean;
  /**
   * `installed` (waits for settings), `active`, `degraded` (fails, will be tried again), `disabled`,
   * `uninstalled` (the data is kept).
   */
  state: string;
  /** Disk space of the module's own tables. */
  tables_bytes: number;
  updated_at: Time;
  version: string;
}

export interface NewApiClient {
  expires_at?: Time | null;
  name: string;
  permissions: string[];
  store_id?: string | null;
}

export interface NewStore {
  code: string;
  currency: string;
  /** For example `uk` or `pt-BR`. */
  locale: string;
  name: string;
  timezone: string;
}

export interface Obstacle {
  /** `not_newer`, `other_publisher` or `db_closed`. */
  code: string;
  detail: string;
}

export interface PackageForm {
  /** Permission keys the owner has agreed to, separated by commas. */
  accept?: string | null;
  /** `true` to install a package without a signature. */
  allow_unsigned?: string | null;
  file: Blob;
}

export interface Password {
  password: string;
}

export interface PatchStaff {
  disabled?: boolean | null;
  grants?: RoleGrant[] | null;
  name?: string | null;
}

export interface PatchStore {
  domains?: string[] | null;
  name?: string | null;
  status?: string | null;
  timezone?: string | null;
}

export interface PermissionView {
  key: string;
  /** Needs a second factor by default. */
  strong: boolean;
}

export interface Problem {
  /** Stable; clients translate it. */
  code: string;
  /** In English, for developers. */
  detail: string;
  /** Which field is wrong, if it is about one. */
  field?: string | null;
  status: number;
}

export interface Profile {
  email?: string | null;
  /** Those of them that cover the whole business, not just some stores. */
  everywhere: string[];
  id?: string | null;
  mfa: boolean;
  name?: string | null;
  /** What the UI should show. The server checks every request anyway. */
  permissions: string[];
  /** `anonymous`, `needs_code` or `signed_in`. */
  state: string;
}

export interface PutSettings {
  /** `null` removes the value, and the inherited one is in force again. */
  values: Record<string, unknown>;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface RecoveryCodes {
  /** Shown once. */
  codes: string[];
}

export interface ResetAccess {
  /** Also switch the second factor off: the person has lost the phone. */
  drop_mfa: boolean;
}

export interface Resolve {
  id: string;
  /** `false` drops it. */
  retry: boolean;
}

export interface Role {
  name: string;
  permissions: string[];
}

/** A role given for everything, one store or one vendor. */
export interface RoleGrant {
  role_id: string;
  store_id?: string | null;
  vendor_id?: string | null;
}

export interface RoleView {
  id: string;
  /** How many people have it. */
  members: number;
  name: string;
  permissions: string[];
}

export interface ScheduleView {
  cron: string;
  kind: string;
  last_run_at?: Time | null;
  module_id?: string | null;
  next_run_at: Time;
}

export interface SettingsView {
  /** What is really in force. */
  effective: Record<string, unknown>;
  /** Values set exactly here, not inherited. */
  own: Record<string, unknown>;
  /** Names of secrets that have a value here. The values themselves are never shown. */
  secrets: string[];
  /** Pass it back when saving, so that two people do not overwrite each other. */
  version: number;
}

export interface SignIn {
  email: string;
  password: string;
}

export interface SignedIn {
  /** Ask for the code from the app next. */
  needs_code: boolean;
}

export interface StaffView {
  created_at: Time;
  email: string;
  grants: RoleGrant[];
  id: string;
  mfa: boolean;
  name: string;
  /** `invited`, `active` or `disabled`. */
  status: string;
}

export interface StoreView {
  code: string;
  default_currency: string;
  default_locale: string;
  /** The first one is primary. */
  domains: string[];
  id: string;
  name: string;
  /** `draft`, `live`, `maintenance` or `closed`. */
  status: string;
  timezone: string;
}

export type Switch = "enable" | "disable" | "rollback" | "uninstall";

export interface SwitchModule {
  action: Switch;
}

/** RFC 3339, UTC */
export type Time = string;

export interface TotpOffer {
  /** Send it back with the first code. Nothing is stored until then. */
  offer: string;
  /** For typing into the app by hand. */
  secret: string;
  /** For the QR code. */
  uri: string;
}

export interface UploadForm {
  file: Blob;
  /** `true` for files that are given out only by temporary links. */
  private?: string | null;
}

export interface UseLink {
  /** Only for the very first link, which creates the owner. */
  email?: string | null;
  name?: string | null;
  password: string;
  token: string;
}

export const listApiClients = (signal?: AbortSignal) =>
  send<ApiClientView[]>("GET", "/api-clients", { signal });

export const createApiClient = (a: { body: NewApiClient }, signal?: AbortSignal) =>
  send<ApiKey>("POST", "/api-clients", { body: a.body, signal });

export const revokeApiClient = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/api-clients/${encodeURIComponent(a.id)}`, { signal });

export const listAudit = (a: { before?: string | null; target_kind?: string | null; target_id?: string | null } = {}, signal?: AbortSignal) =>
  send<AuditRecord[]>("GET", "/audit", { query: { before: a.before, target_kind: a.target_kind, target_id: a.target_id }, signal });

/** From the app, or one of the recovery codes. */
export const enterCode = (a: { body: Code }, signal?: AbortSignal) =>
  send<void>("POST", "/auth/code", { body: a.body, signal });

/** Dangerous actions answer `confirm_required` until this has been called. */
export const confirm = (a: { body: Password }, signal?: AbortSignal) =>
  send<void>("POST", "/auth/confirm", { body: a.body, signal });

export const linkInfo = (a: { body: Link }, signal?: AbortSignal) =>
  send<LinkInfo>("POST", "/auth/link", { body: a.body, signal });

export const useLink = (a: { body: UseLink }, signal?: AbortSignal) =>
  send<SignedIn>("POST", "/auth/link/use", { body: a.body, signal });

export const me = (signal?: AbortSignal) =>
  send<Profile>("GET", "/auth/me", { signal });

export const changePassword = (a: { body: ChangePassword }, signal?: AbortSignal) =>
  send<void>("POST", "/auth/password", { body: a.body, signal });

export const signIn = (a: { body: SignIn }, signal?: AbortSignal) =>
  send<SignedIn>("POST", "/auth/sign-in", { body: a.body, signal });

export const signOut = (signal?: AbortSignal) =>
  send<void>("POST", "/auth/sign-out", { signal });

export const enableTotp = (a: { body: EnableTotp }, signal?: AbortSignal) =>
  send<RecoveryCodes>("PUT", "/auth/totp", { body: a.body, signal });

export const disableTotp = (signal?: AbortSignal) =>
  send<void>("DELETE", "/auth/totp", { signal });

export const offerTotp = (signal?: AbortSignal) =>
  send<TotpOffer>("POST", "/auth/totp/offer", { signal });

export const listMedia = (a: { before?: string | null } = {}, signal?: AbortSignal) =>
  send<MediaView[]>("GET", "/media", { query: { before: a.before }, signal });

export const uploadMedia = (a: { body: UploadForm }, signal?: AbortSignal) =>
  send<Created>("POST", "/media", { form: a.body, signal });

export const deleteMedia = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/media/${encodeURIComponent(a.id)}`, { signal });

/** A temporary link to a private file, valid for five minutes. */
export const mediaLink = (a: { id: string }, signal?: AbortSignal) =>
  send<MediaLink>("POST", `/media/${encodeURIComponent(a.id)}/link`, { signal });

export const listModules = (signal?: AbortSignal) =>
  send<ModuleView[]>("GET", "/modules", { signal });

/** Installs a new module or updates an existing one. */
export const installModule = (a: { body: PackageForm }, signal?: AbortSignal) =>
  send<ModuleView>("POST", "/modules", { form: a.body, signal });

/** What the package is and what it asks for. Installs nothing. */
export const inspectModule = (a: { body: PackageForm }, signal?: AbortSignal) =>
  send<Inspection>("POST", "/modules/inspect", { form: a.body, signal });

/** Deletes everything the module has stored. Cannot be undone. */
export const eraseModule = (a: { id: string; body: Erase }, signal?: AbortSignal) =>
  send<void>("POST", `/modules/${encodeURIComponent(a.id)}/erase`, { body: a.body, signal });

export const moduleLog = (a: { id: string; before?: string | null }, signal?: AbortSignal) =>
  send<LogView[]>("GET", `/modules/${encodeURIComponent(a.id)}/log`, { query: { before: a.before }, signal });

/** Data for a table described in the module's manifest: `{"columns": [...], "rows": [...], "next": …}`. */
export const modulePage = (a: { id: string; source: string; store?: string | null; locale?: string | null; cursor?: string | null }, signal?: AbortSignal) =>
  send<Record<string, unknown>>("GET", `/modules/${encodeURIComponent(a.id)}/pages/${encodeURIComponent(a.source)}`, { query: { store: a.store, locale: a.locale, cursor: a.cursor }, signal });

export const moduleSettings = (a: { id: string; store?: string | null }, signal?: AbortSignal) =>
  send<SettingsView>("GET", `/modules/${encodeURIComponent(a.id)}/settings`, { query: { store: a.store }, signal });

/** Checked by the module's own schema. Fields marked `x-secret` are stored encrypted. */
export const putModuleSettings = (a: { id: string; store?: string | null; body: PutSettings }, signal?: AbortSignal) =>
  send<void>("PUT", `/modules/${encodeURIComponent(a.id)}/settings`, { query: { store: a.store }, body: a.body, signal });

export const switchModule = (a: { id: string; body: SwitchModule }, signal?: AbortSignal) =>
  send<void>("POST", `/modules/${encodeURIComponent(a.id)}/state`, { body: a.body, signal });

/** Everything a role may contain, including what installed modules have added. */
export const listPermissions = (signal?: AbortSignal) =>
  send<PermissionView[]>("GET", "/permissions", { signal });

export const listRoles = (signal?: AbortSignal) =>
  send<RoleView[]>("GET", "/roles", { signal });

export const createRole = (a: { body: Role }, signal?: AbortSignal) =>
  send<Created>("POST", "/roles", { body: a.body, signal });

export const updateRole = (a: { id: string; body: Role }, signal?: AbortSignal) =>
  send<void>("PUT", `/roles/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const deleteRole = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/roles/${encodeURIComponent(a.id)}`, { signal });

export const getSettings = (a: { namespace: string; store?: string | null }, signal?: AbortSignal) =>
  send<SettingsView>("GET", `/settings/${encodeURIComponent(a.namespace)}`, { query: { store: a.store }, signal });

export const putSettings = (a: { namespace: string; body: PutSettings }, signal?: AbortSignal) =>
  send<void>("PUT", `/settings/${encodeURIComponent(a.namespace)}`, { body: a.body, signal });

export const listStaff = (signal?: AbortSignal) =>
  send<StaffView[]>("GET", "/staff", { signal });

export const inviteStaff = (a: { body: Invite }, signal?: AbortSignal) =>
  send<Invited>("POST", "/staff", { body: a.body, signal });

export const updateStaff = (a: { id: string; body: PatchStaff }, signal?: AbortSignal) =>
  send<void>("PATCH", `/staff/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const resetAccess = (a: { id: string; body: ResetAccess }, signal?: AbortSignal) =>
  send<Invited>("POST", `/staff/${encodeURIComponent(a.id)}/reset-access`, { body: a.body, signal });

export const listStores = (signal?: AbortSignal) =>
  send<StoreView[]>("GET", "/stores", { signal });

export const createStore = (a: { body: NewStore }, signal?: AbortSignal) =>
  send<Created>("POST", "/stores", { body: a.body, signal });

export const updateStore = (a: { id: string; body: PatchStore }, signal?: AbortSignal) =>
  send<void>("PATCH", `/stores/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const resolveFailed = (a: { body: Resolve }, signal?: AbortSignal) =>
  send<void>("POST", "/system/failed", { body: a.body, signal });

export const health = (signal?: AbortSignal) =>
  send<Health>("GET", "/system/health", { signal });
