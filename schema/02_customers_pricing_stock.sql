-- RustCart: покупці, компанії, ціни, податки, акції, склад

-- ---------- Покупці ----------
CREATE TABLE customer_group (
  id                 uuid PRIMARY KEY,
  code               text NOT NULL UNIQUE,
  label              jsonb NOT NULL,
  requires_approval  boolean NOT NULL DEFAULT false,
  tax_exempt         boolean NOT NULL DEFAULT false,
  show_prices        boolean NOT NULL DEFAULT true      -- ховає ціну лише у відповіді, не в розрахунку
);

CREATE TABLE customer (
  id               uuid PRIMARY KEY,
  store_id         uuid REFERENCES store,               -- NULL = спільний акаунт для всіх магазинів
  group_id         uuid NOT NULL REFERENCES customer_group,
  email            text NOT NULL,
  email_verified_at timestamptz,
  phone            text,                                -- як ввів покупець
  phone_e164       text CHECK (phone_e164 ~ '^\+[1-9][0-9]{6,14}$'),  -- якщо вдалося розпізнати
  first_name       text NOT NULL DEFAULT '',
  last_name        text NOT NULL DEFAULT '',
  password_hash    text,                                -- PHC-рядок; для імпорту — позначена стара схема
  locale           locale_code,
  status           text NOT NULL DEFAULT 'active' CHECK (status IN ('pending','active','blocked','anonymized')),
  created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX customer_email ON customer (store_id, lower(email)) NULLS NOT DISTINCT;

CREATE TABLE company (
  id                    uuid PRIMARY KEY,
  name                  text NOT NULL,
  tax_number            text,
  tax_number_verified_at timestamptz,
  group_id              uuid REFERENCES customer_group,
  status                text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','active','blocked')),
  payment_terms_days    int NOT NULL DEFAULT 0 CHECK (payment_terms_days >= 0),
  credit_currency       currency_code REFERENCES currency,
  credit_limit_minor    bigint NOT NULL DEFAULT 0 CHECK (credit_limit_minor >= 0),
  created_at            timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE company_member (
  company_id          uuid NOT NULL REFERENCES company ON DELETE CASCADE,
  customer_id         uuid NOT NULL REFERENCES customer ON DELETE CASCADE,
  role                text NOT NULL CHECK (role IN ('buyer','approver','admin')),
  order_limit_minor   bigint CHECK (order_limit_minor >= 0),   -- вище ліміту потрібне погодження
  PRIMARY KEY (company_id, customer_id)
);

CREATE TABLE address (
  id           uuid PRIMARY KEY,
  customer_id  uuid REFERENCES customer ON DELETE CASCADE,
  company_id   uuid REFERENCES company ON DELETE CASCADE,
  country      country_code NOT NULL REFERENCES country,
  region_id    uuid REFERENCES region,
  city         text NOT NULL DEFAULT '',
  postcode     text NOT NULL DEFAULT '',
  line1        text NOT NULL DEFAULT '',
  line2        text NOT NULL DEFAULT '',
  recipient    text NOT NULL,
  company_name text NOT NULL DEFAULT '',
  phone        text,
  extra        jsonb NOT NULL DEFAULT '{}',             -- відділення пошти, код домофона, власні поля
  is_default   boolean NOT NULL DEFAULT false,
  CHECK (num_nonnulls(customer_id, company_id) = 1)
);

CREATE TABLE wishlist_item (
  customer_id  uuid NOT NULL REFERENCES customer ON DELETE CASCADE,
  variant_id   uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  added_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (customer_id, store_id, variant_id)
);

CREATE TABLE consent (
  id           uuid PRIMARY KEY,
  customer_id  uuid REFERENCES customer ON DELETE CASCADE,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  subject      text NOT NULL,                           -- e-mail або анонімний id
  purpose      text NOT NULL,                           -- 'newsletter', 'analytics', 'terms:v3'
  granted      boolean NOT NULL,
  source       text NOT NULL,
  at           timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE privacy_request (
  id            uuid PRIMARY KEY,
  customer_id   uuid REFERENCES customer,               -- NULL = гість
  email         text NOT NULL,
  kind          text NOT NULL CHECK (kind IN ('export','erase')),
  status        text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','done','rejected')),
  requested_at  timestamptz NOT NULL DEFAULT now(),
  completed_at  timestamptz
);

-- ---------- Податки ----------
-- Відсоткові ставки за країною вже в міграції 0004_storefront.sql. Тут — решта випадків.
ALTER TABLE tax_rate ALTER COLUMN percent DROP NOT NULL,
  ADD COLUMN kind           text NOT NULL DEFAULT 'percent' CHECK (kind IN ('percent','fixed_per_unit')),
  ADD COLUMN fixed_amount   unit_amount   CHECK (fixed_amount >= 0),
  ADD COLUMN fixed_currency currency_code REFERENCES currency,
  ADD COLUMN priority       int NOT NULL DEFAULT 0,
  ADD COLUMN compound       boolean NOT NULL DEFAULT false,  -- нараховується на базу з попередніми податками
  ADD COLUMN valid_during   tstzrange NOT NULL DEFAULT tstzrange(NULL, NULL),
  ADD CHECK ((kind = 'percent') = (percent IS NOT NULL)),
  ADD CHECK ((kind = 'fixed_per_unit') = (fixed_amount IS NOT NULL AND fixed_currency IS NOT NULL));
ALTER TABLE tax_rule DROP CONSTRAINT tax_rule_pkey,
  ADD COLUMN id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  ADD COLUMN based_on           text NOT NULL DEFAULT 'shipping' CHECK (based_on IN ('shipping','billing','store')),
  ADD COLUMN customer_group_id  uuid REFERENCES customer_group ON DELETE CASCADE,
  ADD UNIQUE NULLS NOT DISTINCT (tax_class_id, tax_rate_id, based_on, customer_group_id);

-- ---------- Прайси ----------
-- Базові прайси, ціни й історія вже в міграції 0003_catalog.sql. Тут — акційні, гуртові й договірні.
ALTER TABLE price_list                                  -- вищий priority перекриває; за рівного діє найнижча ціна
  ADD COLUMN qty_scope    text NOT NULL DEFAULT 'product' CHECK (qty_scope IN ('product','variant')),  -- по чому рахувати поріг
  ADD COLUMN valid_during tstzrange NOT NULL DEFAULT tstzrange(NULL, NULL),
  ADD COLUMN enabled      boolean NOT NULL DEFAULT true;
-- NULL у стовпці = «будь-який».
CREATE TABLE price_list_scope (
  price_list_id      uuid NOT NULL REFERENCES price_list ON DELETE CASCADE,
  store_id           uuid REFERENCES store ON DELETE CASCADE,
  customer_group_id  uuid REFERENCES customer_group ON DELETE CASCADE,
  company_id         uuid REFERENCES company ON DELETE CASCADE,
  UNIQUE NULLS NOT DISTINCT (price_list_id, store_id, customer_group_id, company_id)
);
CREATE TABLE modifier_price (
  price_list_id      uuid NOT NULL REFERENCES price_list ON DELETE CASCADE,
  modifier_value_id  uuid NOT NULL REFERENCES modifier_value ON DELETE CASCADE,
  amount             unit_amount NOT NULL,              -- може бути від'ємним
  PRIMARY KEY (modifier_value_id, price_list_id)
);

-- ---------- Акції й купони ----------
-- Самі акції й коди вже в міграції 0011_cart.sql.
-- Лічильник на покупця. Міняє його лише тригер promotion_redemption (03_sales.sql).
CREATE TABLE promotion_usage (
  promotion_id  uuid NOT NULL REFERENCES promotion ON DELETE CASCADE,
  customer_key  text NOT NULL,                          -- id покупця або хеш e-mail гостя
  used          int NOT NULL CHECK (used >= 0),
  PRIMARY KEY (promotion_id, customer_key)
);

-- ---------- Склад ----------
-- Склади, залишки й журнал уже в міграції 0011_cart.sql.
ALTER TABLE stock_location
  ADD COLUMN address       jsonb NOT NULL DEFAULT '{}',
  ADD COLUMN is_pickup     boolean NOT NULL DEFAULT false,
  ADD COLUMN opening_hours jsonb NOT NULL DEFAULT '{}';   -- для сторінки «Наші магазини»
CREATE TABLE stock_location_store (
  location_id  uuid NOT NULL REFERENCES stock_location ON DELETE CASCADE,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  PRIMARY KEY (location_id, store_id)
);
CREATE TABLE stock_reservation (
  id           uuid PRIMARY KEY,
  variant_id   uuid NOT NULL REFERENCES variant,
  location_id  uuid NOT NULL REFERENCES stock_location,
  qty          quantity NOT NULL CHECK (qty > 0),
  order_id     uuid NOT NULL,
  status       text NOT NULL DEFAULT 'held' CHECK (status IN ('held','committed','released')),
  expires_at   timestamptz                              -- NULL = не згорає (накладений платіж, рахунок)
);
CREATE INDEX stock_reservation_expiry ON stock_reservation (expires_at) WHERE status = 'held';
CREATE INDEX stock_reservation_order  ON stock_reservation (order_id);

CREATE TABLE back_in_stock_request (
  variant_id   uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  email        text NOT NULL,
  locale       locale_code NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  notified_at  timestamptz,
  PRIMARY KEY (variant_id, store_id, email)
);
