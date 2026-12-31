-- RustCart: platform (stores, access, settings, events, queue, modules)
-- PostgreSQL 16+. The application generates the UUIDv7 primary keys.
-- The rest of the schema sits in schema/ as a draft and moves here with its stages.

CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS btree_gist;

CREATE DOMAIN currency_code AS text CHECK (VALUE ~ '^[A-Z]{3}$');
CREATE DOMAIN locale_code   AS text CHECK (VALUE ~ '^[a-z]{2,3}(-[A-Z][a-z]{3})?(-([A-Z]{2}|[0-9]{3}))?$');
CREATE DOMAIN country_code  AS text CHECK (VALUE ~ '^[A-Z]{2}$');
CREATE DOMAIN quantity      AS numeric(14,3);          -- meters, kilograms, pieces
CREATE DOMAIN unit_amount   AS numeric(20,6);          -- price per unit, before rounding

-- ---------- Reference data ----------
CREATE TABLE currency (
  code      currency_code PRIMARY KEY,
  exponent  smallint NOT NULL CHECK (exponent BETWEEN 0 AND 4),  -- JPY 0, UAH 2, KWD 3
  enabled   boolean  NOT NULL DEFAULT false
);

CREATE TABLE exchange_rate (
  base        currency_code NOT NULL REFERENCES currency,
  quote       currency_code NOT NULL REFERENCES currency,
  rate        numeric(24,12) NOT NULL CHECK (rate > 0),
  source      text NOT NULL,
  fetched_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (base, quote, fetched_at),
  CHECK (base <> quote)
);

CREATE TABLE country (
  code            country_code PRIMARY KEY,
  enabled         boolean NOT NULL DEFAULT true,
  address_format  jsonb   NOT NULL DEFAULT '{}',      -- field order and which fields are required
  postcode_regex  text
);

CREATE TABLE region (
  id            uuid PRIMARY KEY,
  country       country_code NOT NULL REFERENCES country,
  code          text NOT NULL,
  name          text NOT NULL,
  UNIQUE (country, code)
);

CREATE TABLE zone (id uuid PRIMARY KEY, name text NOT NULL);

CREATE TABLE zone_rule (
  id             uuid PRIMARY KEY,
  zone_id        uuid NOT NULL REFERENCES zone ON DELETE CASCADE,
  country        country_code NOT NULL REFERENCES country,
  region_id      uuid REFERENCES region,
  postcode_from  text,
  postcode_to    text,
  is_exclusion   boolean NOT NULL DEFAULT false,
  CHECK ((postcode_from IS NULL) = (postcode_to IS NULL))
);

-- ---------- Stores ----------
CREATE TABLE store (
  id                uuid PRIMARY KEY,
  code              text NOT NULL UNIQUE,
  name              text NOT NULL,
  status            text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','live','maintenance','closed')),
  default_locale    locale_code   NOT NULL,
  default_currency  currency_code NOT NULL REFERENCES currency,
  timezone          text  NOT NULL DEFAULT 'UTC',
  legal_entity      jsonb NOT NULL DEFAULT '{}',      -- seller's legal details for documents
  theme_id          uuid,
  created_at        timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE store_domain (
  host            text PRIMARY KEY CHECK (host = lower(host)),
  store_id        uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  is_primary      boolean NOT NULL DEFAULT false
);
CREATE UNIQUE INDEX store_domain_primary ON store_domain (store_id) WHERE is_primary;

CREATE TABLE store_locale (
  store_id    uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  locale      locale_code NOT NULL,
  host        text REFERENCES store_domain,           -- separate domain for the language, if needed
  url_prefix  text NOT NULL DEFAULT '',               -- '' or 'uk'
  fallback    locale_code,
  position    int  NOT NULL DEFAULT 0,
  PRIMARY KEY (store_id, locale),
  UNIQUE NULLS NOT DISTINCT (store_id, host, url_prefix)
);

CREATE TABLE store_currency (
  store_id       uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  currency       currency_code NOT NULL REFERENCES currency,
  price_rounding jsonb NOT NULL DEFAULT '{}',         -- rule for "pretty" prices after conversion
  PRIMARY KEY (store_id, currency)
);

-- Vendor. A regular store has a single "house" vendor, a marketplace has many.
CREATE TABLE vendor (
  id            uuid PRIMARY KEY,
  code          text NOT NULL UNIQUE,
  name          text NOT NULL,
  is_house      boolean NOT NULL DEFAULT false,
  status        text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','active','suspended','closed')),
  legal_entity  jsonb NOT NULL DEFAULT '{}',
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX vendor_single_house ON vendor (is_house) WHERE is_house;

-- ---------- Access ----------
CREATE TABLE staff_user (
  id             uuid PRIMARY KEY,
  email          text NOT NULL,
  name           text NOT NULL,
  password_hash  text,
  status         text NOT NULL DEFAULT 'active' CHECK (status IN ('invited','active','disabled')),
  totp_secret    bytea,                               -- encrypted; not NULL = second factor enabled
  totp_last_step bigint,                              -- a code cannot be used twice
  recovery_codes text[] NOT NULL DEFAULT '{}',        -- hashes of one-time codes
  created_at     timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX staff_user_email ON staff_user (lower(email));

CREATE TABLE staff_role (
  id           uuid PRIMARY KEY,
  name         text NOT NULL UNIQUE,
  permissions  text[] NOT NULL DEFAULT '{}'           -- 'catalog.product.write', 'sales.refund.create'
);

-- A role is granted for everything, for one store or for one vendor.
CREATE TABLE staff_grant (
  id         uuid PRIMARY KEY,
  user_id    uuid NOT NULL REFERENCES staff_user ON DELETE CASCADE,
  role_id    uuid NOT NULL REFERENCES staff_role,
  store_id   uuid REFERENCES store  ON DELETE CASCADE,
  vendor_id  uuid REFERENCES vendor ON DELETE CASCADE,
  UNIQUE NULLS NOT DISTINCT (user_id, role_id, store_id, vendor_id)
);

CREATE TABLE session (
  token_hash   bytea PRIMARY KEY,                     -- SHA-256 of the token; the token itself is not stored
  subject_kind text NOT NULL CHECK (subject_kind IN ('staff','customer')),
  subject_id   uuid NOT NULL,
  mfa_passed   boolean NOT NULL DEFAULT false,
  confirmed_at timestamptz NOT NULL DEFAULT now(),    -- when the password was last entered: for dangerous actions
  ip           inet,
  user_agent   text,
  created_at   timestamptz NOT NULL DEFAULT now(),
  last_seen_at timestamptz NOT NULL DEFAULT now(),
  expires_at   timestamptz NOT NULL
);
CREATE INDEX session_subject ON session (subject_kind, subject_id);
CREATE INDEX session_expiry  ON session (expires_at);

-- One-time links: first owner, invitation, password reset.
CREATE TABLE auth_token (
  token_hash  bytea PRIMARY KEY,
  kind        text NOT NULL CHECK (kind IN ('setup','invite','password_reset')),
  user_id     uuid REFERENCES staff_user ON DELETE CASCADE,
  -- NULL for links made on the command line. The link works while this person outranks user_id.
  issued_by   uuid REFERENCES staff_user ON DELETE CASCADE,
  expires_at  timestamptz NOT NULL,
  CHECK ((kind = 'setup') = (user_id IS NULL))
);

-- Brute-force protection, see auth/throttle.rs. Keys 'known:…' are networks people have signed in from.
CREATE TABLE auth_throttle (
  key            text PRIMARY KEY,
  failures       int NOT NULL DEFAULT 0,
  blocked_until  timestamptz,
  updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE api_client (
  id           uuid PRIMARY KEY,
  name         text NOT NULL,
  key_prefix   text NOT NULL UNIQUE,
  key_hash     bytea NOT NULL,
  permissions  text[] NOT NULL DEFAULT '{}',
  store_id     uuid REFERENCES store  ON DELETE CASCADE,
  vendor_id    uuid REFERENCES vendor ON DELETE CASCADE,
  ip_allow     inet[] NOT NULL DEFAULT '{}',
  created_by   uuid REFERENCES staff_user,
  created_at   timestamptz NOT NULL DEFAULT now(),
  last_used_at timestamptz,
  revoked_at   timestamptz,
  expires_at   timestamptz
);

CREATE TABLE audit_log (
  id           uuid PRIMARY KEY,
  at           timestamptz NOT NULL DEFAULT now(),
  actor_kind   text NOT NULL CHECK (actor_kind IN ('staff','customer','api','module','system')),
  actor_id     text,
  action       text NOT NULL,
  target_kind  text,
  target_id    text,
  diff         jsonb,
  request_id   text,
  ip           inet
);
CREATE INDEX audit_target ON audit_log (target_kind, target_id, id DESC);

-- ---------- Settings ----------
-- vendor_id: in a marketplace every vendor has their own delivery service keys.
CREATE TABLE setting (
  store_id    uuid REFERENCES store ON DELETE CASCADE,  -- NULL = for all stores
  vendor_id   uuid REFERENCES vendor ON DELETE CASCADE,
  namespace   text NOT NULL,                            -- 'core.checkout', 'module.acme.shipping'
  key         text NOT NULL,
  value       jsonb NOT NULL,
  version     int  NOT NULL DEFAULT 1,
  updated_at  timestamptz NOT NULL DEFAULT now(),
  updated_by  uuid REFERENCES staff_user,
  UNIQUE NULLS NOT DISTINCT (store_id, vendor_id, namespace, key)
);

CREATE TABLE secret (
  store_id    uuid REFERENCES store ON DELETE CASCADE,
  vendor_id   uuid REFERENCES vendor ON DELETE CASCADE,
  namespace   text  NOT NULL,
  key         text  NOT NULL,
  key_id      text  NOT NULL,                           -- which master key encrypted it (rotation)
  nonce       bytea NOT NULL,
  ciphertext  bytea NOT NULL,
  updated_at  timestamptz NOT NULL DEFAULT now(),
  UNIQUE NULLS NOT DISTINCT (store_id, vendor_id, namespace, key)
);

-- ---------- Media and page URLs ----------
CREATE TABLE media (
  id           uuid PRIMARY KEY,
  kind         text NOT NULL CHECK (kind IN ('image','video','file')),
  visibility   text NOT NULL DEFAULT 'public' CHECK (visibility IN ('public','private')),
  storage_key  text NOT NULL UNIQUE,
  sha256       bytea NOT NULL,
  mime         text NOT NULL,
  bytes        bigint NOT NULL CHECK (bytes >= 0),
  width        int,
  height       int,
  folder       text NOT NULL DEFAULT '',
  original_name text NOT NULL,
  alt          jsonb NOT NULL DEFAULT '{}',             -- {"uk":"…","en":"…"}
  created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX media_sha ON media (sha256);

-- One canonical URL per entity; all other rows are automatic 301s.
CREATE TABLE url_route (
  id            uuid PRIMARY KEY,
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  locale        locale_code NOT NULL,
  path          text NOT NULL CHECK (path = lower(path) AND path !~ '^/' AND path !~ '/$'),
  entity_kind   text NOT NULL,
  entity_id     uuid NOT NULL,
  is_canonical  boolean NOT NULL DEFAULT true,
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (store_id, locale, path)
);
CREATE UNIQUE INDEX url_route_canonical
  ON url_route (store_id, locale, entity_kind, entity_id) WHERE is_canonical;

-- URLs that belong to no language: OpenCart legacy, manual redirects, 410.
-- path is the full path from the root, language prefix included.
CREATE TABLE url_redirect (
  id             uuid PRIMARY KEY,
  store_id       uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  path           text NOT NULL,
  code           smallint NOT NULL DEFAULT 301 CHECK (code IN (301, 302, 410)),
  target_locale  locale_code,
  entity_kind    text,
  entity_id      uuid,
  target_path    text,
  UNIQUE (store_id, path),
  CHECK ((entity_kind IS NULL) = (entity_id IS NULL)),
  CHECK (num_nonnulls(entity_id, target_path) = CASE WHEN code = 410 THEN 0 ELSE 1 END)
);

-- Source of truth for cache invalidation. NOTIFY is only a hint to re-read this table.
CREATE TABLE cache_tag (
  tag         text PRIMARY KEY,
  version     bigint NOT NULL DEFAULT 1,
  changed_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX cache_tag_changed ON cache_tag (changed_at);

-- ---------- Events and background jobs ----------
-- Per-entity event counter. Locking its row lines up the transactions of one entity,
-- so a lower number is always committed before a higher one.
CREATE TABLE event_sequence (
  aggregate_id  uuid PRIMARY KEY,
  last          bigint NOT NULL
);

-- An event is written in the same transaction as the data change.
CREATE TABLE event_outbox (
  id              uuid PRIMARY KEY,
  kind            text NOT NULL,                        -- 'order.placed'
  version         smallint NOT NULL DEFAULT 1,
  aggregate_kind  text NOT NULL,
  aggregate_id    uuid NOT NULL,
  sequence        bigint NOT NULL,                      -- event number within the entity
  store_id        uuid,
  payload         jsonb NOT NULL,
  occurred_at     timestamptz NOT NULL DEFAULT now(),
  dispatched_at   timestamptz,                          -- NULL = not yet fanned out to subscribers
  UNIQUE (aggregate_id, sequence)
);
CREATE INDEX event_outbox_pending ON event_outbox (id) WHERE dispatched_at IS NULL;

CREATE TABLE event_delivery (
  event_id         uuid NOT NULL REFERENCES event_outbox ON DELETE CASCADE,
  subscriber       text NOT NULL,                       -- 'core.mail', 'module:acme.crm', 'webhook:<id>'
  aggregate_id     uuid NOT NULL,                       -- an entity's next event waits for the previous one
  sequence         bigint NOT NULL,
  status           text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','done','dead')),
  attempts         int  NOT NULL DEFAULT 0,
  next_attempt_at  timestamptz NOT NULL DEFAULT now(),   -- during an attempt: end of the lease
  last_error       text,
  finished_at      timestamptz,
  PRIMARY KEY (event_id, subscriber)
);
CREATE INDEX event_delivery_due   ON event_delivery (next_attempt_at) WHERE status = 'pending';
CREATE INDEX event_delivery_order ON event_delivery (subscriber, aggregate_id, sequence) WHERE status = 'pending';

CREATE TABLE job (
  id            uuid PRIMARY KEY,
  queue         text NOT NULL DEFAULT 'default',
  kind          text NOT NULL,
  payload       jsonb NOT NULL,
  priority      smallint NOT NULL DEFAULT 100,
  status        text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','running','done','dead')),
  unique_key    text,
  attempts      int NOT NULL DEFAULT 0,
  max_attempts  int NOT NULL DEFAULT 10,
  run_at        timestamptz NOT NULL DEFAULT now(),
  locked_by     text,
  locked_until  timestamptz,
  last_error    text,
  created_at    timestamptz NOT NULL DEFAULT now(),
  finished_at   timestamptz
);
CREATE INDEX job_due ON job (queue, priority, run_at) WHERE status = 'queued';
CREATE INDEX job_stuck ON job (locked_until) WHERE status = 'running';
-- Waiting jobs only: if the data changes while one is running, one more gets queued.
CREATE UNIQUE INDEX job_unique_queued ON job (kind, unique_key)
  WHERE unique_key IS NOT NULL AND status = 'queued';
CREATE UNIQUE INDEX job_unique_running ON job (kind, unique_key)
  WHERE unique_key IS NOT NULL AND status = 'running';
CREATE INDEX job_finished ON job (finished_at) WHERE status = 'done';

CREATE TABLE schedule (
  id           uuid PRIMARY KEY,
  kind         text NOT NULL,
  module_id    text,
  cron         text NOT NULL,
  timezone     text NOT NULL DEFAULT 'UTC',
  enabled      boolean NOT NULL DEFAULT true,
  next_run_at  timestamptz NOT NULL,
  last_run_at  timestamptz,
  UNIQUE NULLS NOT DISTINCT (kind, module_id)
);

CREATE TABLE webhook (
  id          uuid PRIMARY KEY,
  store_id    uuid REFERENCES store ON DELETE CASCADE,
  url         text NOT NULL CHECK (url ~ '^https://'),
  events      text[] NOT NULL,
  enabled     boolean NOT NULL DEFAULT true,
  created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE idempotency_key (
  scope            text NOT NULL,                       -- subject + operation + cart
  key              text NOT NULL,
  request_hash     bytea NOT NULL,
  locked_until     timestamptz NOT NULL,                -- process crashed: after this time the request can be resumed
  response_status  smallint,                            -- NULL = the request is still running
  response_body    jsonb,
  expires_at       timestamptz NOT NULL,
  PRIMARY KEY (scope, key)
);

-- ---------- Modules ----------
-- Every package version the owner has ever installed: this is what rollback works from.
CREATE TABLE module_package (
  module_id        text NOT NULL,
  version          text NOT NULL,
  sha256           bytea NOT NULL,
  storage_key      text NOT NULL,
  manifest         jsonb NOT NULL,
  settings_schema  jsonb,
  idle_memory      bigint NOT NULL DEFAULT 0,          -- of one instance; decides how many calls run at once
  signed_by        bytea,                               -- publisher key; NULL = unsigned
  added_at         timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (module_id, version)
);

-- "Uninstall" sets uninstalled and keeps everything. The row goes away only with "Erase data".
CREATE TABLE module (
  id                   text PRIMARY KEY CHECK (id ~ '^[a-z][a-z0-9-]*\.[a-z][a-z0-9-]*$'),  -- 'acme.nova-post'
  version              text NOT NULL,
  api_version          text NOT NULL,
  state                text NOT NULL CHECK (state IN ('installed','active','degraded','disabled','failed','uninstalled')),
  manifest             jsonb NOT NULL,
  granted_permissions  jsonb NOT NULL DEFAULT '[]',
  publisher_key        bytea,                           -- an update must be signed with this same key
  previous_version     text,                            -- for rollback
  last_error           text,
  installed_at         timestamptz NOT NULL DEFAULT now(),
  updated_at           timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (id, version) REFERENCES module_package (module_id, version),
  FOREIGN KEY (id, previous_version) REFERENCES module_package (module_id, version)
);

CREATE TABLE module_hook (
  module_id       text NOT NULL REFERENCES module ON DELETE CASCADE,
  capability      text NOT NULL,                        -- 'price-adjuster', 'event-handler:order.placed'
  store_id        uuid REFERENCES store ON DELETE CASCADE,
  priority        int  NOT NULL DEFAULT 100,
  failure_policy  text NOT NULL CHECK (failure_policy IN ('skip','block','retry')),
  enabled         boolean NOT NULL DEFAULT true,
  UNIQUE NULLS NOT DISTINCT (module_id, capability, store_id)
);

CREATE TABLE module_kv (
  module_id   text NOT NULL REFERENCES module ON DELETE CASCADE,
  store_id    uuid REFERENCES store ON DELETE CASCADE,
  key         text NOT NULL,
  value       bytea NOT NULL CHECK (octet_length(value) <= 1048576),
  expires_at  timestamptz,
  UNIQUE NULLS NOT DISTINCT (module_id, store_id, key)
);

CREATE TABLE module_log (
  id         uuid PRIMARY KEY,
  module_id  text NOT NULL REFERENCES module ON DELETE CASCADE,
  at         timestamptz NOT NULL DEFAULT now(),
  level      text NOT NULL CHECK (level IN ('debug','info','warn','error')),
  message    text NOT NULL,
  fields     jsonb NOT NULL DEFAULT '{}',
  request_id text
);
CREATE INDEX module_log_recent ON module_log (module_id, id DESC);

-- ---------- Maintenance ----------
CREATE TABLE backup_run (
  id           uuid PRIMARY KEY,
  started_at   timestamptz NOT NULL DEFAULT now(),
  finished_at  timestamptz,
  status       text NOT NULL DEFAULT 'running' CHECK (status IN ('running','done','failed')),
  location     text,
  bytes        bigint,
  verified_at  timestamptz,
  error        text
);

-- The oldest application version that still understands this schema. A migration that removes something raises it.
CREATE TABLE schema_compat (
  only_row     boolean PRIMARY KEY DEFAULT true CHECK (only_row),
  min_version  int[] NOT NULL
);
INSERT INTO schema_compat (min_version) VALUES ('{0,1,0}');

-- Arbitrary entity fields, for both the owner and modules (namespace = module id).
CREATE TABLE metafield (
  owner_kind  text NOT NULL,
  owner_id    uuid NOT NULL,
  namespace   text NOT NULL,
  key         text NOT NULL,
  value       jsonb NOT NULL,
  PRIMARY KEY (owner_kind, owner_id, namespace, key)
);
CREATE INDEX metafield_lookup ON metafield (owner_kind, namespace, key);

CREATE TABLE custom_field (
  id           uuid PRIMARY KEY,
  owner_kind   text NOT NULL CHECK (owner_kind IN ('customer','address','company','order','product','category')),
  key          text NOT NULL,
  kind         text NOT NULL CHECK (kind IN ('text','textarea','number','bool','date','time','datetime','select','multiselect','file')),
  label        jsonb NOT NULL,
  rules        jsonb NOT NULL DEFAULT '{}',             -- whether required, regex, customer groups, values
  position     int NOT NULL DEFAULT 0,
  UNIQUE (owner_kind, key)
);
