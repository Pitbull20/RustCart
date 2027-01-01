// Generated from openapi.json by `npm run generate`. Do not edit.
import { address, send } from "./http";

/** A word about the order: for those who work here, or for the customer, who gets it by mail. */
export interface AddNote {
  text?: string;
  to_customer?: boolean;
}

/** Where it goes and who it is for. */
export interface Address {
  city?: string;
  company?: string;
  /** Two letters. */
  country?: string;
  /** `address`, `branch` of a post office, `pickup`, or `none` if there is nothing to bring. */
  kind?: string;
  /** The street, or the number of the post office. */
  line1?: string;
  line2?: string;
  name?: string;
  postcode?: string;
  region?: string;
  tax_number?: string;
}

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

export interface Area {
  /** It does not go there, although it goes to the rest of the country. */
  closed?: boolean;
  /** Empty: everywhere that no other area names. */
  countries?: string[];
  /** Only these postcodes of the countries: `79000`, all that begin so: `79*`, from one to another: `01001..04999`. */
  postcodes?: string[];
  /** From the lowest. The first one begins with zero. */
  steps?: Step[];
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

export interface Attribute {
  /** For `enum`. */
  choices: AttributeChoice[];
  code: string;
  comparable: boolean;
  filterable: boolean;
  id: string;
  /** `text`, `number`, `bool`, `date` or `enum`. Cannot be changed. */
  kind: string;
  label: Record<string, string>;
  /** How many products have it. */
  products: number;
  /** For numbers: `W`, `cm`. */
  unit: string;
  /** Pass it back when saving. */
  version: number;
}

export interface AttributeChoice {
  code: string;
  id: string;
  label: Record<string, string>;
}

export interface AttributeChoiceInput {
  code?: string | null;
  id?: string | null;
  label?: Record<string, string>;
}

export interface AttributeInput {
  /** All choices in their order. One without `id` is new; one that is not here is removed. */
  choices?: AttributeChoiceInput[];
  /** Made from the label if empty. */
  code?: string | null;
  comparable?: boolean;
  filterable?: boolean;
  /** Only for a new one: values of other products would lose their meaning. */
  kind?: string | null;
  label?: Record<string, string>;
  unit?: string;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

/** Numbers and dates are strings, written exactly as they are stored. */
export type AttributeValue = {
  kind: "text";
  /** In several languages. */
  value: Record<string, string>;
} | {
  kind: "number";
  value: string;
} | {
  kind: "bool";
  value: boolean;
} | {
  kind: "date";
  /** `2026-12-31` */
  value: string;
} | {
  kind: "enum";
  /** Ids of choices. */
  value: string[];
};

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

/** Lines that the shop makes by itself. */
export type AutoTarget = {
  kind: "categories";
} | {
  kind: "heading";
};

export interface BackupView {
  bytes?: number | null;
  error?: string | null;
  started_at: Time;
  status: string;
  verified_at?: Time | null;
}

export interface BaseCurrency {
  code: string;
  /** Decimal places: 2 for UAH, 0 for JPY. */
  exponent: number;
  prices_include_tax: boolean;
}

export type Basis = "flat" | "weight" | "items";

export interface Block {
  content: BlockContent;
  from?: Time | null;
  /** Made by the editor and stays the same when the block is moved. */
  id: string;
  /** Languages that it is shown in. Empty means all of them. */
  locales?: string[];
  until?: Time | null;
}

export type BlockContent = {
  html: Record<string, string>;
  kind: "text";
} | {
  kind: "slides";
  slides: Slide[];
} | {
  kind: "products";
  /** Up to 24. */
  limit: number;
  source: ProductSource;
  title?: Record<string, string>;
} | {
  /** In this order. Empty means all of the upper level. */
  ids?: string[];
  kind: "categories";
  title?: Record<string, string>;
} | ModuleContent & {
  kind: "module";
};

export interface Brand {
  /** Of its page, in all languages. Empty for a moment after a store or a brand has come from an older version. */
  address: string;
  id: string;
  media_id?: string | null;
  name: string;
  translations: Record<string, BrandText>;
  /** Pass it back when saving. */
  version: number;
}

/** Missing fields stay as they are. */
export interface BrandChanges {
  /** `null` makes a new one out of the name. The old one leads to the new one. */
  address?: string | null;
  media_id?: string | null;
  name?: string | null;
  /** What is not mentioned stays as it is; `null` removes the entry. */
  translations?: Record<string, null | BrandText> | null;
}

export interface BrandText {
  description_html?: string;
  meta_description?: string;
  meta_title?: string;
}

export interface BrandView {
  id: string;
  media_id?: string | null;
  name: string;
  products: number;
}

export interface Bulk {
  action: BulkAction;
  /** Up to 500. */
  ids: string[];
}

export type BulkAction = {
  do: "set_status";
  status: string;
} | {
  /** `null` takes the brand away. */
  brand_id?: string | null;
  do: "set_brand";
} | {
  categories: string[];
  do: "add_categories";
} | {
  categories: string[];
  do: "remove_categories";
} | {
  do: "add_stores";
  stores: string[];
} | {
  do: "remove_stores";
  stores: string[];
} | {
  /** Shows the present price crossed out next to the new, lower one. */
  cross_out?: boolean;
  currency: string;
  do: "change_prices";
  /** `-10` makes everything ten per cent cheaper. */
  percent: string;
  /** `1` rounds to whole hryvnias, `0.01` to kopecks. */
  round_to: string;
} | {
  do: "delete";
};

export interface BulkFailure {
  code: string;
  detail: string;
  id: string;
  /** Empty if there is no such product any more. */
  title: string;
}

export interface BulkResult {
  changed: number;
  failed: BulkFailure[];
  /** Already were like that. */
  unchanged: number;
}

/** Nothing has been sent yet, and nothing will be. */
export interface CancelOrder {
  notify?: boolean;
  /** The customer sees it. */
  reason?: string;
  /** Give back everything that has been paid. */
  refund?: boolean;
  version?: number | null;
}

/**
 * Takes the money that is held at the bank of the customer: all of it. Whoever wants less gives the rest back, and everybody
 * sees why.
 */
export interface CaptureOrder {
  version?: number | null;
}

/** What forms of the catalogue need to know before they can be drawn. */
export interface CatalogMeta {
  /** Currencies that have a base price. */
  currencies: BaseCurrency[];
  /** The main one goes first. */
  languages: string[];
  main_language: string;
  tax_classes: TaxClass[];
}

export interface Category {
  /** Of its page, in every language that has a text. */
  addresses: Record<string, string>;
  id: string;
  media_id?: string | null;
  parent_id?: string | null;
  status: string;
  stores: string[];
  translations: Record<string, CategoryText>;
  /** Pass it back when saving. */
  version: number;
}

/** Missing fields stay as they are. */
export interface CategoryChanges {
  /** What is not mentioned stays as it is; `null` removes the entry. */
  addresses?: Record<string, null | string> | null;
  media_id?: string | null;
  status?: string | null;
  stores?: string[] | null;
  /** What is not mentioned stays as it is; `null` removes the entry. */
  translations?: Record<string, null | CategoryText> | null;
}

/** One line of the tree. */
export interface CategoryNode {
  id: string;
  media_id?: string | null;
  /** Names in all languages. */
  names: Record<string, string>;
  parent_id?: string | null;
  /**
   * Products that lie right here, without those in subcategories: `direct=true` in the list shows the same ones.
   * With subcategories it would take a third of a second in a big shop.
   */
  products: number;
  /** `active` or `hidden`. */
  status: string;
  stores: string[];
}

export interface CategoryText {
  description_html?: string;
  meta_description?: string;
  meta_title?: string;
  name?: string;
}

export interface ChangePassword {
  new: string;
  old: string;
}

export type ChargeKind = "shipping" | "handling" | "low_order" | "payment" | "other";

export type Choice = Provider & {
  /** Where it sends messages about this store. */
  hook: string;
  /** Why nobody can pay with it in this store yet. */
  trouble?: string | null;
};

export interface Code {
  code: string;
}

export interface CodeRow {
  code: string;
  limit_total?: number | null;
  used: number;
}

/** Everything has to be true. What is not named does not matter. */
export interface Conditions {
  /** And what it is never for. */
  except?: Selection;
  /** What it is for. Empty: everything. */
  goods?: Selection;
  /** How many of the goods that it is for. */
  min_qty?: string | null;
  /** Of all goods in the basket before discounts, by currencies. */
  min_total?: Record<string, string>;
}

export interface ContentPage {
  /** In every language that has a text. */
  addresses: Record<string, string>;
  id: string;
  /** `draft` or `published`. */
  status: string;
  stores: string[];
  translations: Record<string, PageText>;
  /** Pass it back when saving. */
  version: number;
}

export interface Created {
  id: string;
}

export interface EditFiles {
  /** By path. `null` returns the file of the folder. Files that are not mentioned stay as they are. */
  changes: Record<string, string | null>;
  version?: number | null;
}

export type Effect = {
  kind: "percent";
  percent: string;
} | {
  amounts: Record<string, string>;
  kind: "amount";
} | {
  amounts: Record<string, string>;
  kind: "each";
} | {
  free: number;
  kind: "free";
  take: number;
} | {
  kind: "free_delivery";
  /** Ways of delivery that it is for. Empty: any. */
  methods?: string[];
};

export interface EnableTotp {
  code: string;
  offer: string;
}

export interface Erase {
  /** The id of the module, typed by hand. */
  confirm: string;
}

/** Packing, a small order, a way to pay that costs money. */
export interface Extra {
  amounts?: Record<string, string>;
  kind: ChargeKind;
  /** Of goods after discounts together with their delivery. */
  percent?: string;
  when?: When;
}

export interface ExtraCharge {
  enabled: boolean;
  id: string;
  label: Record<string, string>;
  rule: Extra;
  tax_class: string;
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

export interface FileText {
  /** The theme that `text` is of. */
  from: string;
  /** What is there without changes made in the admin panel: of the folder, or of the parent. */
  original?: string | null;
  /** As it is in the draft, or as everybody sees it. */
  text: string;
  /** Pass it back when saving. */
  version: number;
}

export interface FilesOfTheme {
  files: ThemeFile[];
  has_draft: boolean;
  live?: number | null;
  /** The draft cannot be built, so it cannot be published. */
  problem?: string | null;
  revisions: ThemeRevision[];
  /** Stores that will be seen in another way after publishing. */
  stores: string[];
  /** Pass it back when changing something. 0 if nobody has touched it yet. */
  version: number;
}

/** How a title has been understood. */
export interface HeaderCell {
  /** `name:uk`, `price:UAH`… `null`: the column is not used. */
  column?: string | null;
  title: string;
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

/** How errors of lines look in the API. */
export interface ImportRowError {
  code: string;
  /** Empty if it is about the whole line. */
  column: string;
  detail: string;
}

export interface ImportRowView {
  /** Cells by column. */
  data: Record<string, string>;
  error?: ImportRowError | null;
  /** As a spreadsheet numbers them: the header is line 1. */
  line: number;
}

export interface ImportView {
  columns: HeaderCell[];
  /** Products. */
  created: number;
  created_at: Time;
  /** Lines that point to variants which already exist. */
  existing: number;
  /** Lines with errors, including those found while checking. */
  failed: number;
  file_name: string;
  finished_at?: Time | null;
  id: string;
  /** Lines that have been gone through. */
  processed: number;
  /**
   * `ready` (checked, waits for a decision), `running`, `stuck` (an error of the shop has stopped it, it can be
   * started again), `done` or `cancelled`.
   */
  state: string;
  /** Lines in the file. */
  total: number;
  unchanged: number;
  updated: number;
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

export type Layout = LayoutView & {
  /** Goes to the address of the page as `?draft=…` and shows the draft to anybody for a week. */
  preview: string;
  /** Places that the theme has on such pages. */
  slots: string[];
};

export interface LayoutLine {
  entity_id?: string | null;
  /** There is something that has not been published. */
  has_draft: boolean;
  kind: PageKind;
  /** The revision on show. `null`: as the theme has it. */
  live?: number | null;
  /** Names of the thing in all languages, if it is a layout of one. */
  names: Record<string, string>;
}

export interface LayoutView {
  /** `standard` is what the owner has made for all pages of the kind. */
  common: boolean;
  /** What is being prepared; `null` if it is the same as what is on show. */
  draft?: Record<string, Block[]> | null;
  live?: number | null;
  /** What visitors see; `null`: as the theme has it. */
  published?: Record<string, Block[]> | null;
  /** The latest go first. */
  revisions: Revision[];
  /** What stands there while this layout has nothing of its own: blocks of all such pages, or those of the theme. */
  standard: Record<string, Block[]>;
  /** Blocks that a newer version of the program has made and this one does not know. Saving loses them. */
  unread: number;
  /** Pass it back when changing something. 0 if nobody has touched it yet. */
  version: number;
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

/** Things are kept by their ids, so nothing breaks when an address or a name changes. */
export type LinkTarget = {
  kind: "home";
} | {
  id: string;
  kind: "category";
} | {
  id: string;
  kind: "product";
} | {
  id: string;
  kind: "page";
} | {
  kind: "url";
  url: string;
};

export interface LogView {
  at: Time;
  fields: Record<string, unknown>;
  id: string;
  level: string;
  message: string;
}

export interface MailInput {
  /** The address that letters come from. Mail servers usually want it to be the one of the account. */
  from?: string;
  /** Empty: no letters are sent. For a store: through the common server. */
  host?: string;
  /** Where new orders are told about. Several addresses are separated by commas. */
  notify?: string;
  port?: number | null;
  /** `tls`, `starttls` or `none`. */
  security?: string;
  user?: string;
}

export interface MailView {
  common?: MailInput | null;
  /** There is a password. It is never shown. */
  has_password: boolean;
  /** What is written here. */
  own: MailInput;
  /** Letters can be sent. */
  ready: boolean;
  version: number;
}

export interface MediaLink {
  url: string;
}

export interface MediaView {
  bytes: number;
  created_at: Time;
  height?: number | null;
  id: string;
  kind: string;
  mime: string;
  original_name: string;
  visibility: string;
  /** In pixels, for pictures. */
  width?: number | null;
}

export interface MenuLine {
  children?: MenuLine[];
  /** In several languages. Without it the name of the thing itself is shown, always the current one. */
  label?: Record<string, string>;
  target: MenuTarget;
}

export type MenuTarget = AutoTarget | LinkTarget;

export interface MenuView {
  items: MenuLine[];
  slot: string;
  /** Lines that a newer version of the program has made and this one does not know. Saving loses them. */
  unread: number;
  /** Pass it back when saving. */
  version: number;
}

export interface Menus {
  /** Those that the owner has made. */
  menus: MenuView[];
  /** Places that the theme has. */
  slots: string[];
  /** What stands in the other places. */
  standard: MenuLine[];
}

/** A block that the owner may put on a page. */
export interface ModuleBlock {
  about: Record<string, string>;
  block: string;
  module: string;
  module_name: Record<string, string>;
  /** JSON Schema of its settings. `null` if it has none. */
  settings_schema?: Record<string, unknown> | null;
  title: Record<string, string>;
}

/** Made by a module. If the module is off, there is nothing on the page. */
export interface ModuleContent {
  block: string;
  module: string;
  /** By the schema of the block. */
  settings?: Record<string, unknown>;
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

export interface Move {
  /** The neighbour to stand in front of; `null` is the last place. */
  before?: string | null;
  /** `null` is the top level. */
  parent_id?: string | null;
}

export interface NewApiClient {
  expires_at?: Time | null;
  name: string;
  permissions: string[];
  store_id?: string | null;
}

export interface NewCategory {
  changes: CategoryChanges;
  parent_id?: string | null;
}

export interface NewCodes {
  /** Up to 10000 at once. */
  count: number;
  prefix?: string;
}

export interface NewLabel {
  /** In the main language. */
  label: string;
}

export interface NewStore {
  code: string;
  /** Two letters, for example `UA`. */
  country?: string | null;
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

export interface OptionInput {
  /** Made from the label if empty. */
  code?: string | null;
  /** `buttons` if empty. */
  display?: string | null;
  label?: Record<string, string>;
  /** All values in their order. A value without `id` is new; one that is not here is removed. */
  values?: OptionValueInput[];
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface OptionType {
  code: string;
  /** `buttons`, `select`, `swatch` or `image`. */
  display: string;
  id: string;
  label: Record<string, string>;
  /** How many products have it. */
  products: number;
  values: OptionValue[];
  /** Pass it back when saving. */
  version: number;
}

export interface OptionValue {
  code: string;
  id: string;
  label: Record<string, string>;
  media_id?: string | null;
  /** `#rrggbb` */
  swatch?: string | null;
}

export interface OptionValueInput {
  code?: string | null;
  id?: string | null;
  label?: Record<string, string>;
  media_id?: string | null;
  swatch?: string | null;
}

export interface OrderCharge {
  discount_minor: number;
  gross_minor: number;
  /** `shipping`, `handling`, `low_order`, `payment` or `other`. */
  kind: string;
  name: string;
  net_minor: number;
  tax_minor: number;
}

/** How much work there is, whatever is being looked for. */
export interface OrderCounts {
  money_left: number;
  to_ship: number;
  unpaid: number;
}

export interface OrderDiscount {
  amount_minor: number;
  code?: string | null;
  label: string;
}

export interface OrderEvent {
  /** `customer`, `system`, `staff` or `api`. */
  actor: string;
  at: Time;
  customer_visible: boolean;
  data: Record<string, unknown>;
  id: string;
  /**
   * `placed`, `paid`, `authorized`, `processing`, `payment_failed`, `refund_asked`, `refunded`, `refund_failed`, `refund_unclear`, `chargeback`,
   * `chargeback_won`, `let_go`, `money_left`, `revived`, `shipped`, `cancelled`, `note`, `letter` or `no_letter`.
   */
  kind: string;
  message: string;
  /** Who has done it, if it was a person who works here. */
  staff?: string | null;
}

export interface OrderLine {
  discount_minor: number;
  gross_minor: number;
  id: string;
  kind: string;
  media_id?: string | null;
  name: string;
  net_minor: number;
  /** `Color: red, Size: 42` */
  options: string[];
  product: string;
  qty: string;
  shipped: string;
  sku: string;
  tax_minor: number;
  /** As the customer has seen it. */
  unit_price: string;
  variant: string;
}

export interface OrderOperation {
  amount_minor: number;
  at: Time;
  /** Nobody knows how it has ended, and whoever has looked into the account of the provider may say it. */
  can_settle: boolean;
  /** Why it has failed, or why nobody knows yet. */
  error?: string | null;
  id: string;
  /** `authorize`, `capture`, `refund`, `void`, `chargeback` or `chargeback_reversal`. */
  kind: string;
  reason: string;
  reference?: string | null;
  /** `pending`, `succeeded` or `failed`. */
  state: string;
}

export interface OrderPage {
  counts: OrderCounts;
  items: OrderRow[];
  total: number;
}

export interface OrderPayment {
  amount_minor: number;
  /** Held at the bank of the customer, and not taken yet. */
  authorized_minor: number;
  captured_minor: number;
  charged_back_minor: number;
  id: string;
  /** `core.cod`, `core.invoice`, `core.trial` or a module. */
  module: string;
  /** Empty if the money has come in another way than the customer has chosen. */
  name: string;
  /** The first goes first. */
  operations: OrderOperation[];
  /** What the provider calls it. */
  reference?: string | null;
  refunded_minor: number;
  /** `created`, `action_required`, `pending`, `authorized`, `captured`, `failed` or `cancelled`. */
  state: string;
  /** No real money. */
  test: boolean;
}

export interface OrderRow {
  /** The customer has gone to pay and has not paid yet. Most of those who leave there never come back. */
  awaits_money: boolean;
  currency: string;
  email: string;
  /** How many digits after the point it has: 2 for UAH, 0 for JPY. */
  exponent: number;
  /** `unfulfilled`, `partial`, `fulfilled` or `not_required`. */
  fulfillment_status: string;
  id: string;
  lines: number;
  name: string;
  number: string;
  /** How it is paid, as the customer has seen it. */
  payment?: string | null;
  /** `unpaid`, `pending`, `authorized`, `partially_paid`, `paid`, `overpaid`, `partially_refunded` or `refunded`. */
  payment_status: string;
  /** `address`, `branch`, `pickup` or `none`. */
  place: string;
  placed_at: Time;
  shipping?: string | null;
  /** `open`, `completed` or `cancelled`. */
  state: string;
  store: string;
  /** No real money has been paid. */
  test: boolean;
  total_minor: number;
}

export interface OrderShipment {
  carrier: string;
  id: string;
  lines: ShippedLine[];
  shipped_at?: Time | null;
  state: string;
  tracking_no: string;
  tracking_url: string;
}

export interface OrderTax {
  amount_minor: number;
  base_minor: number;
  country?: string | null;
  name: string;
  percent: string;
}

/** All sums are in cents of `currency`. */
export interface OrderView {
  address: Address;
  /** The customer has gone to pay and has not paid yet. Nobody has written to them. */
  awaits_money: boolean;
  charges: OrderCharge[];
  /** Of the customer. */
  comment: string;
  currency: string;
  customer_ip?: string | null;
  discounts: OrderDiscount[];
  /** How many orders this customer has made before, by the address of mail. */
  earlier: number;
  email: string;
  /** The latest goes first. */
  events: OrderEvent[];
  /** How many digits after the point it has: 2 for UAH, 0 for JPY. */
  exponent: number;
  fulfillment_status: string;
  id: string;
  lines: OrderLine[];
  locale: string;
  net_minor: number;
  number: string;
  payment_due_at?: Time | null;
  payment_status: string;
  payments: OrderPayment[];
  phone: string;
  placed_at: Time;
  /** How the customer has seen prices. */
  prices_include_tax: boolean;
  shipments: OrderShipment[];
  state: string;
  store: string;
  tax_minor: number;
  taxes: OrderTax[];
  total_minor: number;
  /** Pass it back with every change. */
  version: number;
}

export interface PackageForm {
  /** Permission keys the owner has agreed to, separated by commas. */
  accept?: string | null;
  /** `true` to install a package without a signature. */
  allow_unsigned?: string | null;
  file: Blob;
}

/** Missing fields stay as they are. */
export interface PageChanges {
  /** What is not mentioned stays as it is; `null` removes the entry. */
  addresses?: Record<string, null | string> | null;
  status?: string | null;
  stores?: string[] | null;
  /** What is not mentioned stays as it is; `null` removes the entry. */
  translations?: Record<string, null | PageText> | null;
}

/** What sort of pages a layout is for. */
export type PageKind = "home" | "category" | "product" | "page" | "search";

/** One line of the list. */
export interface PageLine {
  id: string;
  /** `draft` or `published`. */
  status: string;
  stores: string[];
  /** In all languages. */
  titles: Record<string, string>;
  updated_at: Time;
}

export interface PageText {
  body_html?: string;
  meta_description?: string;
  meta_title?: string;
  title?: string;
}

export interface Password {
  password: string;
}

export interface PatchBrand {
  changes: BrandChanges;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface PatchCategory {
  changes: CategoryChanges;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface PatchPage {
  changes: PageChanges;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface PatchProduct {
  changes: ProductChanges;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface PatchStaff {
  disabled?: boolean | null;
  grants?: RoleGrant[] | null;
  name?: string | null;
}

export interface PatchStore {
  /** `null` forgets it, and prices are shown as they are written. */
  country?: string | null;
  /** The whole list; the default currency has to stay. */
  currencies?: string[] | null;
  domains?: string[] | null;
  /** The whole list; the default language has to stay. */
  locales?: string[] | null;
  name?: string | null;
  show_prices_with_tax?: boolean | null;
  status?: string | null;
  /** `line` or `document`. */
  tax_rounding?: string | null;
  timezone?: string | null;
}

export interface PatchWords {
  /** `null` returns the text of the theme. Keys that are not mentioned stay as they are. */
  words: Record<string, string | null>;
}

/** The money has come. */
export interface PayOrder {
  /** All that is left, if it is not written. */
  amount?: string | null;
  /** For those who work here: the number of a bank document. */
  note?: string;
  /** Write to the customer. */
  notify?: boolean;
  version?: number | null;
}

export type PaymentKind = "cod" | "invoice" | "module";

export interface PaymentMethod {
  enabled: boolean;
  /** An order that has not been paid by then is cancelled, and its goods can be sold to others. */
  hold_days?: number | null;
  /** The same as `hold_days` for those who pay at once: how long the goods wait for them, in minutes. */
  hold_minutes?: number | null;
  id: string;
  /** What to do after the order: the bank account. Customers see it on the page of the order and in the letter. */
  instructions?: Record<string, string>;
  kind: PaymentKind;
  label: Record<string, string>;
  /** One of the methods that the provider has. */
  method?: string;
  /** Next to it in the checkout. */
  note?: Record<string, string>;
  /** Who takes the money: a module, or `core.trial` that only pretends. Only of the kind `module`. */
  provider?: string | null;
  when?: When;
}

export interface PermissionView {
  key: string;
  /** Needs a second factor by default. */
  strong: boolean;
}

export interface PriceRange {
  max: string;
  min: string;
}

/** Amounts are strings: `"149.90"`. JSON numbers would pass through binary fractions on their way. */
export interface PriceView {
  amount: string;
  /** The old price that is crossed out next to it. */
  compare_at?: string | null;
}

export interface PricesTax {
  currency: string;
  include_tax: boolean;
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

export interface Product {
  /** Of its page, in every language that has a text. */
  addresses: Record<string, string>;
  /** By the id of the attribute. */
  attributes: Record<string, AttributeValue>;
  brand_id?: string | null;
  /** The main one goes first. */
  categories: string[];
  created_at: Time;
  id: string;
  /** `physical`, `digital` or `service`. */
  kind: string;
  max_qty?: string | null;
  /** Pictures and videos in their order. */
  media: string[];
  min_qty: string;
  /** Option types that variants differ in. */
  options: string[];
  qty_step: string;
  /** Other products that this one leads to, by the reason. */
  relations: Record<string, string[]>;
  /** `draft`, `active` or `archived`. */
  status: string;
  /** Where it is sold. */
  stores: string[];
  tags: Record<string, string[]>;
  tax_class_id: string;
  translations: Record<string, ProductText>;
  updated_at: Time;
  variants: Variant[];
  /** Pass it back when saving. */
  version: number;
  /** Which of them are videos. */
  videos: string[];
}

/** Missing fields stay as they are. */
export interface ProductChanges {
  /** What is not mentioned stays as it is; `null` removes the entry. */
  addresses?: Record<string, null | string> | null;
  /** What is not mentioned stays as it is; `null` removes the entry. */
  attributes?: Record<string, null | AttributeValue> | null;
  brand_id?: string | null;
  /** The first one is the main one. */
  categories?: string[] | null;
  kind?: string | null;
  max_qty?: string | null;
  /** Pictures and videos in their order. */
  media?: string[] | null;
  min_qty?: string | null;
  /** Changing the set of options needs `variants` too. */
  options?: string[] | null;
  qty_step?: string | null;
  /** Reasons that are not mentioned stay as they are. */
  relations?: Record<string, string[]> | null;
  status?: string | null;
  stores?: string[] | null;
  /** Languages that are not mentioned stay as they are. */
  tags?: Record<string, string[]> | null;
  tax_class_id?: string | null;
  /** What is not mentioned stays as it is; `null` removes the entry. */
  translations?: Record<string, null | ProductText> | null;
  /** All variants in their order; those that are not here are removed. */
  variants?: VariantInput[] | null;
}

export interface ProductPage {
  items: ProductRow[];
  /** Pass it as `cursor` to get the next page. `null` on the last one. */
  next?: string | null;
  /** How many there are in all, but not more than 10000. */
  total: number;
  /** There are more than `total`. */
  total_is_partial: boolean;
}

export interface ProductRow {
  brand?: string | null;
  id: string;
  kind: string;
  /** The first picture. */
  media_id?: string | null;
  /** By currency. */
  prices: Record<string, PriceRange>;
  /** Of the first variant. */
  sku: string;
  status: string;
  /** In how many stores it is sold. */
  stores: number;
  title: string;
  updated_at: Time;
  variants: number;
  version: number;
}

export type ProductSource = {
  kind: "newest";
} | {
  kind: "discounted";
} | {
  id: string;
  kind: "category";
} | {
  ids: string[];
  kind: "chosen";
};

export interface ProductText {
  description_html?: string;
  meta_description?: string;
  meta_title?: string;
  name?: string;
  summary?: string;
}

export interface Profile {
  /** And those that somebody has only in some stores. */
  by_store: Record<string, string[]>;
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

export type Promotion = PromotionInput & {
  id: string;
  /** How many codes there are besides `code`. */
  more_codes: number;
  used: number;
  /** Pass it back when saving. */
  version: number;
};

export interface PromotionInput {
  /** Does not work together with others like this one: the customer gets the best of them. */
  alone?: boolean;
  /**
   * The one that is written here by hand; many others may be made besides it. While the promotion works by itself,
   * codes only wait, and `null` leaves this one as it is. An empty text takes it away, and another promotion can have it.
   */
  code?: string | null;
  conditions?: Conditions;
  effect?: Effect | null;
  ends_at?: Time | null;
  /** What customers see next to the discount. */
  label?: Record<string, string>;
  limit_per_customer?: number | null;
  /** How many orders may use it. */
  limit_total?: number | null;
  /** For the owner. */
  name?: string;
  /** Those with a higher one are counted first. */
  priority?: number;
  /** It works only for those who have typed a code. */
  requires_code?: boolean;
  starts_at?: Time | null;
  /** `draft`, `active` or `archived`. */
  status?: string;
  /** None: in every store. */
  stores?: string[];
}

export interface PromotionRow {
  /** One of the codes. */
  code?: string | null;
  codes: number;
  effect: Effect;
  ends_at?: Time | null;
  id: string;
  limit_total?: number | null;
  name: string;
  requires_code: boolean;
  starts_at?: Time | null;
  /** `draft`, `active` or `archived`. */
  status: string;
  used: number;
}

/** Somebody who takes money, as the owner chooses them. */
export interface Provider {
  id: string;
  /** It wants to be told where to send its messages. */
  listens: boolean;
  methods: Record<string, Record<string, string>>;
  name: Record<string, string>;
}

export interface Publish {
  version?: number | null;
}

export interface PublishFiles {
  version: number;
}

export interface PutDraft {
  /** `null` throws the draft away. */
  slots?: Record<string, Block[]> | null;
  version?: number | null;
}

export interface PutMail {
  mail: MailInput;
  /** Without it the one that is there stays. An empty one is forgotten. */
  password?: string | null;
  version?: number | null;
}

export interface PutMenu {
  /** `null` forgets it, and the menu is as the theme has it. */
  items?: MenuLine[] | null;
  /** From the last read; 0 if there was no menu. */
  version?: number | null;
}

export interface PutOn {
  theme: string;
}

export interface PutPromotion {
  promotion: PromotionInput;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface PutSelling {
  selling: SellingInput;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export interface PutSettings {
  /** `null` removes the value, and the inherited one is in force again. */
  values: Record<string, unknown>;
  /** From the last read; protects from overwriting somebody else's changes. */
  version?: number | null;
}

export type Reason = "correction" | "receipt" | "import";

export interface RecoveryCodes {
  /** Shown once. */
  codes: string[];
}

/** Gives money back: through the one who has taken it, or by hand if that was cash or a bank account. */
export interface RefundOrder {
  /** All that is left, if it is not written. */
  amount?: string | null;
  notify?: boolean;
  /** Which one, if there have been several. Otherwise the latest that has money. */
  payment?: string | null;
  /** The customer sees it. */
  reason?: string;
  version?: number | null;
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

export interface Revert {
  /** `null`: as the theme has it. */
  revision?: number | null;
  version?: number | null;
}

export interface RevertFiles {
  /** `null`: files of the folder, without any changes. */
  revision?: number | null;
  version?: number | null;
}

export interface Revision {
  number: number;
  published_at: Time;
  /** `null` if this person is not here any more. */
  published_by?: string | null;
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

/** Any of these. */
export interface Selection {
  brands?: string[];
  /** With everything inside of them. */
  categories?: string[];
  products?: string[];
}

export type Selling = SellingInput & {
  /** Pass it back when saving. */
  version: number;
};

export interface SellingInput {
  /** `needed`, `optional` or `no`. */
  ask_phone: string;
  extras: ExtraCharge[];
  /** Goes before the number of an order: `UA-1001`. */
  order_prefix: string;
  payments: PaymentMethod[];
  /** What stays the same where the tax is another one: `price` that the customer pays or `net` that is left without it. */
  price_abroad: string;
  shippings: ShippingMethod[];
  /** What is paid in countries that have no rates of their own: `home` for the tax of the store, `none` for nothing. */
  tax_abroad: string;
  /** A page with the conditions. Nobody can buy without agreeing to it. */
  terms_page?: string | null;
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

/** A provider has not said clearly whether money has gone back or has been taken. Somebody has looked there and knows. */
export interface SettleOperation {
  /** It has been done, or will be. Otherwise it can be tried again. */
  done: boolean;
  transaction: string;
}

export interface ShipLine {
  line: string;
  qty: string;
}

/** The goods have gone, or the customer has come for them. */
export interface ShipOrder {
  /** Who brings it, as the customer knows them. */
  carrier?: string;
  /** Everything that is left, if it is empty. */
  lines?: ShipLine[];
  notify?: boolean;
  tracking_no?: string;
  /** Where the customer can look where it is. */
  tracking_url?: string;
  version?: number | null;
}

export interface ShippedLine {
  line: string;
  qty: string;
}

export type ShippingKind = "address" | "branch" | "pickup";

export interface ShippingMethod {
  enabled: boolean;
  /** A new one comes with a new id. */
  id: string;
  kind: ShippingKind;
  label: Record<string, string>;
  /** How long it takes. For a pickup: where to come and when. */
  note?: Record<string, string>;
  tariff: Tariff;
  tax_class: string;
  when?: When;
}

/** Names of ways of delivery, for promotions that are for some of them. */
export interface ShippingName {
  id: string;
  label: Record<string, string>;
  store: string;
}

export interface SignIn {
  email: string;
  password: string;
}

export interface SignedIn {
  /** Ask for the code from the app next. */
  needs_code: boolean;
}

export interface Slide {
  /** What the picture says to those who do not see it. Not needed if the title says the same. */
  alt?: Record<string, string>;
  link?: LinkTarget | null;
  media_id: string;
  /** For narrow screens, if the wide one is not readable there. */
  narrow_media_id?: string | null;
  text?: Record<string, string>;
  title?: Record<string, string>;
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

export interface Step {
  amounts?: Record<string, string>;
  /** From so many kilograms or pieces on. */
  from?: string;
  /** For each one above `from`, besides the amount. */
  per_unit?: Record<string, string>;
}

export interface StockChange {
  backorder?: string | null;
  /** Or how many have come or gone: `-2`. */
  delta?: string | null;
  note?: string;
  /** How many there are. `null`: do not count them any more. */
  on_hand?: string | null;
  reason?: Reason;
  /** What the person has seen in `on_hand`, also `null`. If it has changed since then, nothing is written over it. */
  seen?: string | null;
}

/** Of one variant, in all places together. */
export interface StockLevel {
  /** What can still be sold. */
  available?: string | null;
  /** How many may be sold before they come. */
  backorder: string;
  /** `null`: nobody counts them, and it is always on sale. */
  on_hand?: string | null;
  /** Promised to customers, but not sent yet. */
  reserved: string;
}

export interface StockMovement {
  at: Time;
  delta: string;
  note: string;
  /** `sale`, `return`, `receipt`, `correction`, `transfer` or `import`. */
  reason: string;
  /** Who has done it, if it was a person. */
  staff?: string | null;
}

export interface StockPage {
  items: StockRow[];
  total: number;
}

export type StockRow = StockLevel & {
  media_id?: string | null;
  /** Values of options by languages, in the order of options. */
  options: Record<string, string>[];
  product: string;
  sku: string;
  title: string;
  variant: string;
};

export interface StoreTheme {
  /** What the rest is about. */
  code: string;
  /** The theme cannot be built, and the last version that could is shown. */
  problem?: string | null;
  /** Fields of the form, as `theme.toml` describes them. */
  settings: Record<string, unknown>[];
  /** Goes to the address of the shop as `?theme=…` and lets anybody see it in this theme for a day. */
  trial: string;
  /** Only what differs from the defaults. */
  values: Record<string, unknown>;
  /** Pass it back when saving. */
  version: number;
  /** What the store wears. */
  worn: string;
}

export interface StoreView {
  code: string;
  /** Where the store sells from. Its taxes are in the prices that strangers see. */
  country?: string | null;
  /** Currencies of the store, the default one goes first. */
  currencies: string[];
  default_currency: string;
  default_locale: string;
  /** The first one is primary. */
  domains: string[];
  id: string;
  /** Languages of the store, the default one goes first. */
  locales: string[];
  name: string;
  show_prices_with_tax: boolean;
  /** `draft`, `live`, `maintenance` or `closed`. */
  status: string;
  /** `line`: the tax is rounded in every line of an order, `document`: once for all of it. */
  tax_rounding: string;
  timezone: string;
}

export type Switch = "enable" | "disable" | "rollback" | "uninstall";

export interface SwitchModule {
  action: Switch;
}

export interface TableForm {
  file: Blob;
}

/** What a way of delivery costs. */
export interface Tariff {
  /** Where it goes. The most exact one counts: a postcode, then a country, then the rest of the world. */
  areas?: Area[];
  by?: Basis;
  /** Costs nothing from this sum of goods after discounts on. */
  free_from?: Record<string, string>;
  /** In kilograms. Nothing heavier is taken. */
  max_weight?: string | null;
}

export interface TaxClass {
  id: string;
  name: string;
}

export interface TaxClassInput {
  name: string;
}

export interface TaxRate {
  /** What it is taken from. */
  classes: string[];
  country: string;
  id: string;
  /** As it is written in a receipt: `VAT 20%`. */
  name: string;
  percent: string;
}

export interface TaxRateInput {
  classes: string[];
  country: string;
  name: string;
  percent: string;
}

export interface Taxes {
  /** The standard one goes first. Every product belongs to one of them. */
  classes: TaxClass[];
  /** How prices of the catalogue are written, for each currency. */
  prices: BaseCurrency[];
  rates: TaxRate[];
}

export interface TestMail {
  /** Try the settings that are common for all stores, and not those of this one. */
  common?: boolean;
  /** Whose letter it is. */
  store: string;
  to: string;
}

export interface TestedMail {
  /** What the mail server has answered, if it did not take the letter. */
  trouble?: string | null;
}

export interface ThemeFile {
  bytes: number;
  /** Changed in the admin panel, and everybody sees it. */
  changed: boolean;
  /** Changed in the draft. */
  drafted: boolean;
  /** The theme whose file is in use: a parent if this one does not cover it. */
  from: string;
  path: string;
  /** Pictures and fonts are changed only in the folder. */
  text: boolean;
}

export interface ThemeLine {
  code: string;
  description: string;
  /** Empty if the theme cannot be read. */
  name: string;
  /** Why it cannot be put on. */
  problem?: string | null;
  version: string;
}

export interface ThemeRevision {
  /** Which files are not as in the folder. */
  files: string[];
  number: number;
  published_at: Time;
  /** `null` if this person is not here any more. */
  published_by?: string | null;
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

export interface Tune {
  /** All that has to differ from the defaults. What is not mentioned is as the theme has it. */
  values: Record<string, unknown>;
  version?: number | null;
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

export interface Variant {
  /** `ean`, `mpn`, … */
  codes: Record<string, string>;
  height_mm?: string | null;
  id: string;
  length_mm?: string | null;
  /** Pictures of the product that show exactly this variant. */
  media: string[];
  prices: Record<string, PriceView>;
  sku: string;
  /** `active` or `hidden`. */
  status: string;
  /** A value of every option of the product, in the same order. */
  values: string[];
  weight_g?: string | null;
  width_mm?: string | null;
}

/** Everything about the variant: what is missing here is removed from it. */
export interface VariantInput {
  codes?: Record<string, string>;
  height_mm?: string | null;
  /** Without it the variant is looked for by its SKU, and if there is none, it is new. */
  id?: string | null;
  length_mm?: string | null;
  media?: string[];
  prices?: Record<string, PriceView>;
  /** Given by the shop if empty. */
  sku?: string | null;
  /** `active` if empty. */
  status?: string | null;
  /** One value of every option of the product. */
  values?: string[];
  weight_g?: string | null;
  width_mm?: string | null;
}

/** When something is offered. Everything has to be true, and what is not named does not matter. */
export interface When {
  /** And less than this. */
  below?: Record<string, string>;
  countries?: string[];
  /** Goods after discounts cost this much or more, by currencies. */
  from?: Record<string, string>;
  /** Only with one of these ways to pay. */
  payments?: string[];
  /** Only with one of these ways of delivery. */
  shippings?: string[];
}

export interface Word {
  key: string;
  /** If it is a text of a module and not of the theme. */
  module?: string | null;
  /** What the owner has written instead. */
  own?: string | null;
  /** The text of the theme. */
  theme: string;
  /** The language that it is really in: the theme may not speak the one that has been asked for. */
  theme_locale: string;
}

export const listApiClients = (signal?: AbortSignal) =>
  send<ApiClientView[]>("GET", "/api-clients", { signal });

export const createApiClient = (a: { body: NewApiClient }, signal?: AbortSignal) =>
  send<ApiKey>("POST", "/api-clients", { body: a.body, signal });

export const revokeApiClient = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/api-clients/${encodeURIComponent(a.id)}`, { signal });

export const listAttributes = (signal?: AbortSignal) =>
  send<Attribute[]>("GET", "/attributes", { signal });

export const createAttribute = (a: { body: AttributeInput }, signal?: AbortSignal) =>
  send<Created>("POST", "/attributes", { body: a.body, signal });

export const updateAttribute = (a: { id: string; body: AttributeInput }, signal?: AbortSignal) =>
  send<void>("PUT", `/attributes/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const deleteAttribute = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/attributes/${encodeURIComponent(a.id)}`, { signal });

/** Adds one choice without touching the others. If there is one with this name or code already, returns it. */
export const addAttributeChoice = (a: { id: string; body: NewLabel }, signal?: AbortSignal) =>
  send<AttributeChoice>("POST", `/attributes/${encodeURIComponent(a.id)}/choices`, { body: a.body, signal });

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

export const listBrands = (signal?: AbortSignal) =>
  send<BrandView[]>("GET", "/brands", { signal });

export const createBrand = (a: { body: BrandChanges }, signal?: AbortSignal) =>
  send<Created>("POST", "/brands", { body: a.body, signal });

export const getBrand = (a: { id: string }, signal?: AbortSignal) =>
  send<Brand>("GET", `/brands/${encodeURIComponent(a.id)}`, { signal });

export const deleteBrand = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/brands/${encodeURIComponent(a.id)}`, { signal });

export const updateBrand = (a: { id: string; body: PatchBrand }, signal?: AbortSignal) =>
  send<void>("PATCH", `/brands/${encodeURIComponent(a.id)}`, { body: a.body, signal });

/** Languages, currencies and tax classes that forms of the catalogue are drawn from. */
export const catalogMeta = (signal?: AbortSignal) =>
  send<CatalogMeta>("GET", "/catalog", { signal });

/** The whole tree as a list: parents go before children, neighbours in their order. */
export const listCategories = (signal?: AbortSignal) =>
  send<CategoryNode[]>("GET", "/categories", { signal });

/** Without `stores` it appears in all of them. */
export const createCategory = (a: { body: NewCategory }, signal?: AbortSignal) =>
  send<Created>("POST", "/categories", { body: a.body, signal });

export const getCategory = (a: { id: string }, signal?: AbortSignal) =>
  send<Category>("GET", `/categories/${encodeURIComponent(a.id)}`, { signal });

/** Products stay. Subcategories have to be moved or deleted first. */
export const deleteCategory = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/categories/${encodeURIComponent(a.id)}`, { signal });

export const updateCategory = (a: { id: string; body: PatchCategory }, signal?: AbortSignal) =>
  send<void>("PATCH", `/categories/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const moveCategory = (a: { id: string; body: Move }, signal?: AbortSignal) =>
  send<void>("POST", `/categories/${encodeURIComponent(a.id)}/move`, { body: a.body, signal });

/** The last fifty. */
export const listImports = (signal?: AbortSignal) =>
  send<ImportView[]>("GET", "/imports", { signal });

/** Reads and checks a CSV file. Nothing changes until it is started. */
export const uploadImport = (a: { body: TableForm }, signal?: AbortSignal) =>
  send<Created>("POST", "/imports", { form: a.body, signal });

export const getImport = (a: { id: string }, signal?: AbortSignal) =>
  send<ImportView>("GET", `/imports/${encodeURIComponent(a.id)}`, { signal });

/** What has been done stays done. */
export const cancelImport = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("POST", `/imports/${encodeURIComponent(a.id)}/cancel`, { signal });

/** A hundred lines at a time. */
export const importRows = (a: { id: string; errors?: boolean; after?: number }, signal?: AbortSignal) =>
  send<ImportRowView[]>("GET", `/imports/${encodeURIComponent(a.id)}/rows`, { query: { errors: a.errors, after: a.after }, signal });

export const startImport = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("POST", `/imports/${encodeURIComponent(a.id)}/start`, { signal });

export const getMail = (a: { store?: string | null } = {}, signal?: AbortSignal) =>
  send<MailView>("GET", "/mail", { query: { store: a.store }, signal });

export const saveMail = (a: { store?: string | null; body: PutMail }, signal?: AbortSignal) =>
  send<void>("PUT", "/mail", { query: { store: a.store }, body: a.body, signal });

/** Sends a letter at once, with what has been saved. */
export const testMail = (a: { body: TestMail }, signal?: AbortSignal) =>
  send<TestedMail>("POST", "/mail/test", { body: a.body, signal });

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

export const listOptions = (signal?: AbortSignal) =>
  send<OptionType[]>("GET", "/options", { signal });

export const createOption = (a: { body: OptionInput }, signal?: AbortSignal) =>
  send<Created>("POST", "/options", { body: a.body, signal });

export const updateOption = (a: { id: string; body: OptionInput }, signal?: AbortSignal) =>
  send<void>("PUT", `/options/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const deleteOption = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/options/${encodeURIComponent(a.id)}`, { signal });

/** Adds one value without touching the others. If there is one with this name or code already, returns it. */
export const addOptionValue = (a: { id: string; body: NewLabel }, signal?: AbortSignal) =>
  send<OptionValue>("POST", `/options/${encodeURIComponent(a.id)}/values`, { body: a.body, signal });

/** The latest go first. */
export const listOrders = (a: { q?: string; only?: "all" | "open" | "to_ship" | "unpaid" | "completed" | "cancelled" | "money_left"; store?: string; page?: number; limit?: number } = {}, signal?: AbortSignal) =>
  send<OrderPage>("GET", "/orders", { query: { q: a.q, only: a.only, store: a.store, page: a.page, limit: a.limit }, signal });

export const getOrder = (a: { id: string }, signal?: AbortSignal) =>
  send<OrderView>("GET", `/orders/${encodeURIComponent(a.id)}`, { signal });

/** Only while nothing has been sent. Its goods can be sold to others again. */
export const cancelOrder = (a: { id: string; body: CancelOrder }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/cancel`, { body: a.body, signal });

/** Takes the money that is held at the bank of the customer. */
export const captureOrder = (a: { id: string; body: CaptureOrder }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/capture`, { body: a.body, signal });

/** Asks the provider now what has become of the payments of this order. */
export const checkPayment = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/check-payment`, { signal });

export const addOrderNote = (a: { id: string; body: AddNote }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/notes`, { body: a.body, signal });

/** The money has come: a courier has brought it, or it is on the bank account. */
export const payOrder = (a: { id: string; body: PayOrder }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/pay`, { body: a.body, signal });

/**
 * Gives money back: through the provider that has taken it, or by hand if that was cash or a bank account. A provider is
 * asked in the background, and the operation stays `pending` until it has answered.
 */
export const refundOrder = (a: { id: string; body: RefundOrder }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/refund`, { body: a.body, signal });

/** For what a provider has not said anything clear about, a refund or taking the money: somebody has looked there and knows. */
export const settleOperation = (a: { id: string; body: SettleOperation }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/settle-operation`, { body: a.body, signal });

/** Writes down a parcel and takes its goods off the stock. Without `lines` it is everything that is left. */
export const shipOrder = (a: { id: string; body: ShipOrder }, signal?: AbortSignal) =>
  send<void>("POST", `/orders/${encodeURIComponent(a.id)}/ship`, { body: a.body, signal });

export const listPages = (signal?: AbortSignal) =>
  send<PageLine[]>("GET", "/pages", { signal });

/** Without `stores` it appears in all of them. */
export const createPage = (a: { body: PageChanges }, signal?: AbortSignal) =>
  send<Created>("POST", "/pages", { body: a.body, signal });

export const getPage = (a: { id: string }, signal?: AbortSignal) =>
  send<ContentPage>("GET", `/pages/${encodeURIComponent(a.id)}`, { signal });

export const deletePage = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/pages/${encodeURIComponent(a.id)}`, { signal });

export const updatePage = (a: { id: string; body: PatchPage }, signal?: AbortSignal) =>
  send<void>("PATCH", `/pages/${encodeURIComponent(a.id)}`, { body: a.body, signal });

/** Everything a role may contain, including what installed modules have added. */
export const listPermissions = (signal?: AbortSignal) =>
  send<PermissionView[]>("GET", "/permissions", { signal });

/** A failure of one product does not stop the others. */
export const bulkProducts = (a: { body: Bulk }, signal?: AbortSignal) =>
  send<BulkResult>("POST", "/product-bulk", { body: a.body, signal });

/** All products that match as CSV, one line for a variant. The same file can be imported back, up to 64 MB of it. */
export const exportProductsUrl = (a: { q?: string; status?: string; category?: string; direct?: boolean; uncategorized?: boolean; brand?: string; store?: string; uses?: string; semicolon?: boolean; brief?: boolean } = {}) =>
  address("/product-export", { q: a.q, status: a.status, category: a.category, direct: a.direct, uncategorized: a.uncategorized, brand: a.brand, store: a.store, uses: a.uses, semicolon: a.semicolon, brief: a.brief });

/** Ids of everything that matches: for "select all" before a bulk action. */
export const productIds = (a: { q?: string; status?: string; category?: string; direct?: boolean; uncategorized?: boolean; brand?: string; store?: string; uses?: string } = {}, signal?: AbortSignal) =>
  send<string[]>("GET", "/product-ids", { query: { q: a.q, status: a.status, category: a.category, direct: a.direct, uncategorized: a.uncategorized, brand: a.brand, store: a.store, uses: a.uses }, signal });

export const listProducts = (a: { q?: string; status?: string; category?: string; direct?: boolean; uncategorized?: boolean; brand?: string; store?: string; uses?: string; sort?: "newest" | "updated" | "name"; cursor?: string; limit?: number } = {}, signal?: AbortSignal) =>
  send<ProductPage>("GET", "/products", { query: { q: a.q, status: a.status, category: a.category, direct: a.direct, uncategorized: a.uncategorized, brand: a.brand, store: a.store, uses: a.uses, sort: a.sort, cursor: a.cursor, limit: a.limit }, signal });

/** Only a name is required. Without `stores` it is sold in all of them; without `variants` it gets one with a number for a SKU. */
export const createProduct = (a: { body: ProductChanges }, signal?: AbortSignal) =>
  send<Created>("POST", "/products", { body: a.body, signal });

export const getProduct = (a: { id: string }, signal?: AbortSignal) =>
  send<Product>("GET", `/products/${encodeURIComponent(a.id)}`, { signal });

export const deleteProduct = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/products/${encodeURIComponent(a.id)}`, { signal });

export const updateProduct = (a: { id: string; body: PatchProduct }, signal?: AbortSignal) =>
  send<void>("PATCH", `/products/${encodeURIComponent(a.id)}`, { body: a.body, signal });

/** A draft with the same contents, new SKUs and without barcodes. */
export const copyProduct = (a: { id: string }, signal?: AbortSignal) =>
  send<Created>("POST", `/products/${encodeURIComponent(a.id)}/copy`, { signal });

export const listPromotions = (signal?: AbortSignal) =>
  send<PromotionRow[]>("GET", "/promotions", { signal });

export const createPromotion = (a: { body: PromotionInput }, signal?: AbortSignal) =>
  send<Created>("POST", "/promotions", { body: a.body, signal });

export const getPromotion = (a: { id: string }, signal?: AbortSignal) =>
  send<Promotion>("GET", `/promotions/${encodeURIComponent(a.id)}`, { signal });

/** Replaces everything in it. */
export const updatePromotion = (a: { id: string; body: PutPromotion }, signal?: AbortSignal) =>
  send<void>("PUT", `/promotions/${encodeURIComponent(a.id)}`, { body: a.body, signal });

/** Only one that no order has. Others go to the archive. */
export const deletePromotion = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/promotions/${encodeURIComponent(a.id)}`, { signal });

export const listCodes = (a: { id: string }, signal?: AbortSignal) =>
  send<CodeRow[]>("GET", `/promotions/${encodeURIComponent(a.id)}/codes`, { signal });

/** Makes many codes, each for one order. */
export const makeCodes = (a: { id: string; body: NewCodes }, signal?: AbortSignal) =>
  send<string[]>("POST", `/promotions/${encodeURIComponent(a.id)}/codes`, { body: a.body, signal });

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

/** Names only, for promotions that are for some of them. */
export const listShippingMethods = (signal?: AbortSignal) =>
  send<ShippingName[]>("GET", "/shipping-methods", { signal });

export const listStaff = (signal?: AbortSignal) =>
  send<StaffView[]>("GET", "/staff", { signal });

export const inviteStaff = (a: { body: Invite }, signal?: AbortSignal) =>
  send<Invited>("POST", "/staff", { body: a.body, signal });

export const updateStaff = (a: { id: string; body: PatchStaff }, signal?: AbortSignal) =>
  send<void>("PATCH", `/staff/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const resetAccess = (a: { id: string; body: ResetAccess }, signal?: AbortSignal) =>
  send<Invited>("POST", `/staff/${encodeURIComponent(a.id)}/reset-access`, { body: a.body, signal });

export const listStock = (a: { q?: string; only?: "all" | "out" | "few" | "short" | "uncounted"; product?: string; page?: number; limit?: number } = {}, signal?: AbortSignal) =>
  send<StockPage>("GET", "/stock", { query: { q: a.q, only: a.only, product: a.product, page: a.page, limit: a.limit }, signal });

export const listStores = (signal?: AbortSignal) =>
  send<StoreView[]>("GET", "/stores", { signal });

export const createStore = (a: { body: NewStore }, signal?: AbortSignal) =>
  send<Created>("POST", "/stores", { body: a.body, signal });

export const updateStore = (a: { id: string; body: PatchStore }, signal?: AbortSignal) =>
  send<void>("PATCH", `/stores/${encodeURIComponent(a.id)}`, { body: a.body, signal });

/** Who can take money in this store, and what keeps the others from it. */
export const listPaymentProviders = (a: { id: string }, signal?: AbortSignal) =>
  send<Choice[]>("GET", `/stores/${encodeURIComponent(a.id)}/payment-providers`, { signal });

export const getSelling = (a: { id: string }, signal?: AbortSignal) =>
  send<Selling>("GET", `/stores/${encodeURIComponent(a.id)}/selling`, { signal });

/** Replaces everything: ways of delivery, ways to pay and charges that are not here are deleted. */
export const saveSelling = (a: { id: string; body: PutSelling }, signal?: AbortSignal) =>
  send<void>("PUT", `/stores/${encodeURIComponent(a.id)}/selling`, { body: a.body, signal });

export const listLayouts = (a: { store: string }, signal?: AbortSignal) =>
  send<LayoutLine[]>("GET", `/stores/${encodeURIComponent(a.store)}/layouts`, { signal });

export const getLayout = (a: { store: string; kind: PageKind; entity?: string | null }, signal?: AbortSignal) =>
  send<Layout>("GET", `/stores/${encodeURIComponent(a.store)}/layouts/${encodeURIComponent(a.kind)}`, { query: { entity: a.entity }, signal });

/** Visitors see nothing of it until it is published. */
export const saveDraft = (a: { store: string; kind: PageKind; entity?: string | null; body: PutDraft }, signal?: AbortSignal) =>
  send<void>("PUT", `/stores/${encodeURIComponent(a.store)}/layouts/${encodeURIComponent(a.kind)}`, { query: { entity: a.entity }, body: a.body, signal });

/** Shows the draft to everybody. */
export const publishLayout = (a: { store: string; kind: PageKind; entity?: string | null; body: Publish }, signal?: AbortSignal) =>
  send<void>("POST", `/stores/${encodeURIComponent(a.store)}/layouts/${encodeURIComponent(a.kind)}/publish`, { query: { entity: a.entity }, body: a.body, signal });

/** Shows what has already been on show once. The draft is thrown away. */
export const showRevision = (a: { store: string; kind: PageKind; entity?: string | null; body: Revert }, signal?: AbortSignal) =>
  send<void>("POST", `/stores/${encodeURIComponent(a.store)}/layouts/${encodeURIComponent(a.kind)}/revert`, { query: { entity: a.entity }, body: a.body, signal });

export const listMenus = (a: { store: string }, signal?: AbortSignal) =>
  send<Menus>("GET", `/stores/${encodeURIComponent(a.store)}/menus`, { signal });

export const saveMenu = (a: { store: string; slot: string; body: PutMenu }, signal?: AbortSignal) =>
  send<void>("PUT", `/stores/${encodeURIComponent(a.store)}/menus/${encodeURIComponent(a.slot)}`, { body: a.body, signal });

/** Blocks that running modules offer. */
export const moduleBlocks = (a: { store: string }, signal?: AbortSignal) =>
  send<ModuleBlock[]>("GET", `/stores/${encodeURIComponent(a.store)}/module-blocks`, { signal });

export const storeTheme = (a: { store: string; theme?: string | null }, signal?: AbortSignal) =>
  send<StoreTheme>("GET", `/stores/${encodeURIComponent(a.store)}/theme`, { query: { theme: a.theme }, signal });

/** All visitors see the store in it at once. */
export const chooseTheme = (a: { store: string; body: PutOn }, signal?: AbortSignal) =>
  send<void>("PUT", `/stores/${encodeURIComponent(a.store)}/theme`, { body: a.body, signal });

export const tuneTheme = (a: { store: string; code: string; body: Tune }, signal?: AbortSignal) =>
  send<void>("PUT", `/stores/${encodeURIComponent(a.store)}/theme/${encodeURIComponent(a.code)}/settings`, { body: a.body, signal });

/**
 * Every text of the theme together with what the owner has written instead. Texts of modules go after them, with the
 * module in front of the key: `acme.faq/title`.
 */
export const getWords = (a: { store: string; locale: string }, signal?: AbortSignal) =>
  send<Word[]>("GET", `/stores/${encodeURIComponent(a.store)}/words/${encodeURIComponent(a.locale)}`, { signal });

export const saveWords = (a: { store: string; locale: string; body: PatchWords }, signal?: AbortSignal) =>
  send<void>("PATCH", `/stores/${encodeURIComponent(a.store)}/words/${encodeURIComponent(a.locale)}`, { body: a.body, signal });

export const resolveFailed = (a: { body: Resolve }, signal?: AbortSignal) =>
  send<void>("POST", "/system/failed", { body: a.body, signal });

export const health = (signal?: AbortSignal) =>
  send<Health>("GET", "/system/health", { signal });

export const getTaxes = (signal?: AbortSignal) =>
  send<Taxes>("GET", "/taxes", { signal });

export const createClass = (a: { body: TaxClassInput }, signal?: AbortSignal) =>
  send<Created>("POST", "/taxes/classes", { body: a.body, signal });

export const updateClass = (a: { id: string; body: TaxClassInput }, signal?: AbortSignal) =>
  send<void>("PUT", `/taxes/classes/${encodeURIComponent(a.id)}`, { body: a.body, signal });

/** The standard class stays: new products get it. */
export const deleteClass = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/taxes/classes/${encodeURIComponent(a.id)}`, { signal });

/** Says how prices in this currency are written in the catalogue. Amounts themselves do not change. */
export const setPrices = (a: { body: PricesTax }, signal?: AbortSignal) =>
  send<void>("PUT", "/taxes/prices", { body: a.body, signal });

/** Rates of one country add up if a class belongs to several of them. */
export const createRate = (a: { body: TaxRateInput }, signal?: AbortSignal) =>
  send<Created>("POST", "/taxes/rates", { body: a.body, signal });

export const updateRate = (a: { id: string; body: TaxRateInput }, signal?: AbortSignal) =>
  send<void>("PUT", `/taxes/rates/${encodeURIComponent(a.id)}`, { body: a.body, signal });

export const deleteRate = (a: { id: string }, signal?: AbortSignal) =>
  send<void>("DELETE", `/taxes/rates/${encodeURIComponent(a.id)}`, { signal });

/** Folders of themes, the standard one first. */
export const listThemes = (signal?: AbortSignal) =>
  send<ThemeLine[]>("GET", "/themes", { signal });

export const themeFile = (a: { code: string; path: string }, signal?: AbortSignal) =>
  send<FileText>("GET", `/themes/${encodeURIComponent(a.code)}/file`, { query: { path: a.path }, signal });

/** Files of the theme and of those that it is made of. */
export const themeFiles = (a: { code: string }, signal?: AbortSignal) =>
  send<FilesOfTheme>("GET", `/themes/${encodeURIComponent(a.code)}/files`, { signal });

/** Goes to the draft. Asks for the password: files run in browsers of those who work here. */
export const editTheme = (a: { code: string; body: EditFiles }, signal?: AbortSignal) =>
  send<void>("PATCH", `/themes/${encodeURIComponent(a.code)}/files`, { body: a.body, signal });

/** Shows the draft to everybody, if it can be built. */
export const publishTheme = (a: { code: string; body: PublishFiles }, signal?: AbortSignal) =>
  send<void>("POST", `/themes/${encodeURIComponent(a.code)}/publish`, { body: a.body, signal });

/** Shows what has already been on show once. The draft is thrown away. */
export const revertTheme = (a: { code: string; body: RevertFiles }, signal?: AbortSignal) =>
  send<void>("POST", `/themes/${encodeURIComponent(a.code)}/revert`, { body: a.body, signal });

/** Writes how many there are. Every change is kept in the journal. */
export const setStock = (a: { id: string; body: StockChange }, signal?: AbortSignal) =>
  send<StockLevel>("PUT", `/variants/${encodeURIComponent(a.id)}/stock`, { body: a.body, signal });

export const listMovements = (a: { id: string }, signal?: AbortSignal) =>
  send<StockMovement[]>("GET", `/variants/${encodeURIComponent(a.id)}/stock/movements`, { signal });
