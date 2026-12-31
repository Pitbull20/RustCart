-- RustCart: баланси, маркетплейс, B2B-пропозиції, цифрові товари, підписки, контент, маркетинг, звіти, імпорт

-- ---------- Подвійний запис: кредит магазину, картки, бали, виплати ----------
CREATE TABLE ledger_account (
  id              uuid PRIMARY KEY,
  kind            text NOT NULL CHECK (kind IN
                  ('customer_credit','gift_card','loyalty','vendor_payable','affiliate_payable',
                   'commission_revenue','clearing','expense')),
  owner_id        uuid,
  unit            text NOT NULL,                        -- код валюти або 'points'
  allow_negative  boolean NOT NULL DEFAULT false,
  balance         bigint NOT NULL DEFAULT 0,
  UNIQUE NULLS NOT DISTINCT (kind, owner_id, unit),
  CONSTRAINT no_overdraft CHECK (allow_negative OR balance >= 0)
);
CREATE TABLE ledger_transaction (
  id         uuid PRIMARY KEY,
  kind       text NOT NULL,                             -- 'commission', 'gift_card.redeem', 'payout'
  ref_kind   text NOT NULL,
  ref_id     uuid NOT NULL,
  note       text NOT NULL DEFAULT '',
  at         timestamptz NOT NULL DEFAULT now(),
  UNIQUE (kind, ref_kind, ref_id)                       -- та сама операція не проводиться двічі
);
CREATE TABLE ledger_entry (
  transaction_id  uuid NOT NULL REFERENCES ledger_transaction,
  account_id      uuid NOT NULL REFERENCES ledger_account,
  amount          bigint NOT NULL CHECK (amount <> 0),
  expires_at      timestamptz,                          -- згоряння балів
  PRIMARY KEY (transaction_id, account_id)
);
CREATE INDEX ledger_entry_account ON ledger_entry (account_id);

CREATE FUNCTION apply_ledger_entry() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP <> 'INSERT' THEN
    RAISE EXCEPTION 'ledger entries are append-only' USING ERRCODE = 'restrict_violation';
  END IF;
  UPDATE ledger_account SET balance = balance + NEW.amount WHERE id = NEW.account_id;
  RETURN NEW;
END $$;
CREATE TRIGGER ledger_apply BEFORE INSERT OR UPDATE OR DELETE ON ledger_entry
  FOR EACH ROW EXECUTE FUNCTION apply_ledger_entry();

CREATE FUNCTION check_ledger_balanced() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF EXISTS (SELECT 1 FROM ledger_entry e JOIN ledger_account a ON a.id = e.account_id
             WHERE e.transaction_id = NEW.transaction_id GROUP BY a.unit HAVING sum(e.amount) <> 0) THEN
    RAISE EXCEPTION 'ledger transaction % is not balanced', NEW.transaction_id USING ERRCODE = 'check_violation';
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER ledger_balanced AFTER INSERT ON ledger_entry
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_ledger_balanced();

CREATE TABLE gift_card (
  id             uuid PRIMARY KEY,
  code_hash      bytea NOT NULL UNIQUE,
  code_hint      text NOT NULL,                         -- останні 4 символи
  account_id     uuid NOT NULL UNIQUE REFERENCES ledger_account,
  order_line_id  uuid REFERENCES order_line,
  recipient      jsonb NOT NULL DEFAULT '{}',
  design         text,
  expires_at     timestamptz,
  disabled_at    timestamptz
);

-- ---------- Маркетплейс ----------
CREATE TABLE commission_rule (
  id           uuid PRIMARY KEY,
  vendor_id    uuid REFERENCES vendor ON DELETE CASCADE,
  category_id  uuid REFERENCES category ON DELETE CASCADE,
  percent      numeric(9,6) NOT NULL DEFAULT 0 CHECK (percent BETWEEN 0 AND 100),
  fixed_minor  bigint NOT NULL DEFAULT 0 CHECK (fixed_minor >= 0),
  currency     currency_code REFERENCES currency,
  CHECK (fixed_minor = 0 OR currency IS NOT NULL),
  UNIQUE NULLS NOT DISTINCT (vendor_id, category_id, currency)
);
CREATE TABLE payout (
  id            uuid PRIMARY KEY,
  account_id    uuid NOT NULL REFERENCES ledger_account, -- борг перед продавцем або партнером
  currency      currency_code NOT NULL REFERENCES currency,
  amount_minor  bigint NOT NULL CHECK (amount_minor > 0),
  state         text NOT NULL DEFAULT 'draft' CHECK (state IN ('draft','approved','sent','paid','failed')),
  provider_ref  text,
  created_at    timestamptz NOT NULL DEFAULT now()
);

-- ---------- B2B: запит ціни ----------
CREATE TABLE price_quote (
  id            uuid PRIMARY KEY,
  number        text NOT NULL UNIQUE,
  store_id      uuid NOT NULL REFERENCES store,
  company_id    uuid REFERENCES company,
  customer_id   uuid REFERENCES customer,
  state         text NOT NULL DEFAULT 'requested'
                CHECK (state IN ('requested','offered','accepted','declined','expired','ordered')),
  currency      currency_code NOT NULL REFERENCES currency,
  revision      int NOT NULL DEFAULT 1,
  valid_until   timestamptz,
  order_id      uuid UNIQUE REFERENCES sales_order,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE price_quote_line (                         -- рядки кожної версії торгу зберігаються
  id           uuid PRIMARY KEY,
  quote_id     uuid NOT NULL REFERENCES price_quote ON DELETE CASCADE,
  revision     int NOT NULL,
  variant_id   uuid NOT NULL REFERENCES variant,
  qty          quantity NOT NULL CHECK (qty > 0),
  asked_price  unit_amount,
  offered_price unit_amount,
  modifiers    jsonb NOT NULL DEFAULT '[]',
  position     int NOT NULL DEFAULT 0
);

-- ---------- Цифрові товари ----------
CREATE TABLE digital_asset (
  id          uuid PRIMARY KEY,
  variant_id  uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  media_id    uuid NOT NULL REFERENCES media,
  label       jsonb NOT NULL,
  version     text NOT NULL DEFAULT '1'
);
CREATE TABLE license_key (
  id             uuid PRIMARY KEY,
  variant_id     uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  key_id         text NOT NULL,
  nonce          bytea NOT NULL,
  key_cipher     bytea NOT NULL,
  key_hash       bytea NOT NULL,
  order_line_id  uuid REFERENCES order_line,            -- NULL = вільний
  UNIQUE (variant_id, key_hash)
);
CREATE INDEX license_key_free ON license_key (variant_id) WHERE order_line_id IS NULL;
CREATE TABLE entitlement (                              -- право покупця на завантаження
  id              uuid PRIMARY KEY,
  order_line_id   uuid NOT NULL REFERENCES order_line,
  customer_id     uuid REFERENCES customer ON DELETE SET NULL,
  asset_id        uuid NOT NULL REFERENCES digital_asset,
  download_limit  int CHECK (download_limit > 0),
  downloads       int NOT NULL DEFAULT 0,
  expires_at      timestamptz,
  revoked_at      timestamptz,
  UNIQUE (order_line_id, asset_id),
  CHECK (download_limit IS NULL OR downloads <= download_limit)
);

-- ---------- Підписки ----------
CREATE TABLE subscription_plan (
  id              uuid PRIMARY KEY,
  label           jsonb NOT NULL,
  interval_unit   text NOT NULL CHECK (interval_unit IN ('day','week','month','year')),
  interval_count  int NOT NULL CHECK (interval_count > 0),
  cycles          int CHECK (cycles > 0),               -- NULL = безстроково
  trial_days      int NOT NULL DEFAULT 0 CHECK (trial_days >= 0),
  price_list_id   uuid NOT NULL REFERENCES price_list,
  enabled         boolean NOT NULL DEFAULT true
);
CREATE TABLE subscription_plan_variant (
  plan_id     uuid NOT NULL REFERENCES subscription_plan ON DELETE CASCADE,
  variant_id  uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  required    boolean NOT NULL DEFAULT false,           -- товар продається лише за підпискою
  PRIMARY KEY (plan_id, variant_id)
);
ALTER TABLE cart_line ADD FOREIGN KEY (subscription_plan_id) REFERENCES subscription_plan;

CREATE TABLE subscription (
  id                  uuid PRIMARY KEY,
  store_id            uuid NOT NULL REFERENCES store,
  customer_id         uuid NOT NULL REFERENCES customer,
  plan_id             uuid NOT NULL REFERENCES subscription_plan,
  origin_order_id     uuid NOT NULL REFERENCES sales_order,
  payment_method_id   uuid REFERENCES saved_payment_method ON DELETE SET NULL,
  state               text NOT NULL CHECK (state IN ('trialing','active','past_due','paused','cancelled','finished')),
  terms               jsonb NOT NULL,                   -- зафіксовані ціна, інтервал, рядки
  shipping_address    jsonb,
  anchor_at           timestamptz NOT NULL,             -- від неї рахуються періоди: 31-ше не «сповзає»
  next_charge_at      timestamptz,
  cancel_at_period_end boolean NOT NULL DEFAULT false
);
CREATE INDEX subscription_due ON subscription (next_charge_at) WHERE state IN ('trialing','active','past_due');
CREATE TABLE subscription_cycle (
  subscription_id  uuid NOT NULL REFERENCES subscription ON DELETE CASCADE,
  number           int  NOT NULL CHECK (number > 0),
  period           tstzrange NOT NULL,
  order_id         uuid REFERENCES sales_order,         -- перше замовлення може відкрити кілька підписок
  state            text NOT NULL CHECK (state IN ('pending','paid','failed','skipped')),
  attempts         int NOT NULL DEFAULT 0,
  PRIMARY KEY (subscription_id, number),                -- період не списується двічі
  UNIQUE (subscription_id, order_id)
);

-- ---------- Контент ----------
CREATE TABLE content_topic (
  id uuid PRIMARY KEY, label jsonb NOT NULL, position int NOT NULL DEFAULT 0
);
CREATE TABLE content_entry (
  id            uuid PRIMARY KEY,
  kind          text NOT NULL CHECK (kind IN ('page','article')),
  topic_id      uuid REFERENCES content_topic,
  author        text NOT NULL DEFAULT '',
  media_id      uuid REFERENCES media,
  status        text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','published','archived')),
  published_at  timestamptz
);
CREATE TABLE content_translation (
  entry_id          uuid NOT NULL REFERENCES content_entry ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  title             text NOT NULL,
  body_html         text NOT NULL DEFAULT '',
  meta_title        text,
  meta_description  text,
  PRIMARY KEY (entry_id, locale)
);
CREATE TABLE content_store (
  entry_id  uuid NOT NULL REFERENCES content_entry ON DELETE CASCADE,
  store_id  uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  PRIMARY KEY (entry_id, store_id)
);
-- Відгуки про товари, коментарі до статей і відповіді на них.
CREATE TABLE feedback (
  id             uuid PRIMARY KEY,
  store_id       uuid NOT NULL REFERENCES store,
  product_id     uuid REFERENCES product ON DELETE CASCADE,
  entry_id       uuid REFERENCES content_entry ON DELETE CASCADE,
  parent_id      uuid REFERENCES feedback ON DELETE CASCADE,
  customer_id    uuid REFERENCES customer ON DELETE SET NULL,
  order_line_id  uuid REFERENCES order_line ON DELETE SET NULL,  -- є = підтверджена покупка
  author         text NOT NULL,
  rating         smallint CHECK (rating BETWEEN 1 AND 5),
  body           text NOT NULL,
  status         text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','spam','rejected')),
  created_at     timestamptz NOT NULL DEFAULT now(),
  CHECK (num_nonnulls(product_id, entry_id) = 1)
);
CREATE INDEX feedback_product ON feedback (product_id, created_at DESC) WHERE status = 'approved';

CREATE TABLE menu (id uuid PRIMARY KEY, store_id uuid NOT NULL REFERENCES store ON DELETE CASCADE, slot text NOT NULL, UNIQUE (store_id, slot));
CREATE TABLE menu_item (
  id         uuid PRIMARY KEY,
  menu_id    uuid NOT NULL REFERENCES menu ON DELETE CASCADE,
  parent_id  uuid REFERENCES menu_item ON DELETE CASCADE,
  label      jsonb NOT NULL,
  target     jsonb NOT NULL,                            -- {"kind":"category","id":"…"} або {"kind":"url",…}
  position   int NOT NULL DEFAULT 0
);

-- ---------- Теми й макети ----------
CREATE TABLE theme (
  id         uuid PRIMARY KEY,
  code       text NOT NULL UNIQUE,
  parent_id  uuid REFERENCES theme,                     -- дочірня тема перекриває файли батьківської
  version    text NOT NULL,
  settings   jsonb NOT NULL DEFAULT '{}'
);
ALTER TABLE store ADD FOREIGN KEY (theme_id) REFERENCES theme;
CREATE TABLE theme_override (                           -- правки з адмінки, з історією
  id            uuid PRIMARY KEY,
  theme_id      uuid NOT NULL REFERENCES theme ON DELETE CASCADE,
  path          text NOT NULL CHECK (path !~ '(^/|\.\.)'),
  revision      int NOT NULL,
  content       text NOT NULL,
  is_published  boolean NOT NULL DEFAULT false,
  created_by    uuid REFERENCES staff_user,
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (theme_id, path, revision)
);
CREATE UNIQUE INDEX theme_override_live ON theme_override (theme_id, path) WHERE is_published;
CREATE TABLE page_layout (                              -- дерево блоків для типу сторінки або однієї сутності
  id           uuid PRIMARY KEY,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  page_kind    text NOT NULL,
  entity_id    uuid,
  revision     int NOT NULL,
  blocks       jsonb NOT NULL,
  is_published boolean NOT NULL DEFAULT false,
  UNIQUE NULLS NOT DISTINCT (store_id, page_kind, entity_id, revision)
);
CREATE UNIQUE INDEX page_layout_live ON page_layout (store_id, page_kind, entity_id) NULLS NOT DISTINCT WHERE is_published;
CREATE TABLE text_override (
  store_id  uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  locale    locale_code NOT NULL,
  key       text NOT NULL,
  value     text NOT NULL,
  PRIMARY KEY (store_id, locale, key)
);

-- ---------- Маркетинг ----------
-- Правила балів: загальні, для групи, категорії або окремого товару (перемагає найконкретніше).
CREATE TABLE loyalty_rule (
  id                 uuid PRIMARY KEY,
  customer_group_id  uuid REFERENCES customer_group ON DELETE CASCADE,
  category_id        uuid REFERENCES category ON DELETE CASCADE,
  product_id         uuid REFERENCES product ON DELETE CASCADE,
  earn_fixed         int CHECK (earn_fixed >= 0),        -- балів за одиницю
  earn_per_unit_spent numeric(12,6) CHECK (earn_per_unit_spent >= 0),
  redeem_price       int CHECK (redeem_price > 0),       -- за скільки балів можна взяти товар
  CHECK (num_nonnulls(category_id, product_id) <= 1),
  UNIQUE NULLS NOT DISTINCT (customer_group_id, category_id, product_id)
);
CREATE TABLE mailing (
  id           uuid PRIMARY KEY,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  audience     jsonb NOT NULL,                           -- підписники, група, покупці товару, партнери
  subject      jsonb NOT NULL,
  body_html    jsonb NOT NULL,
  status       text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','sending','sent','cancelled')),
  send_at      timestamptz
);
CREATE TABLE mailing_recipient (
  mailing_id  uuid NOT NULL REFERENCES mailing ON DELETE CASCADE,
  email       text NOT NULL,
  sent_at     timestamptz,
  error       text,
  PRIMARY KEY (mailing_id, email)                        -- перезапуск не шле лист удруге
);
CREATE TABLE affiliate (
  id           uuid PRIMARY KEY,
  customer_id  uuid NOT NULL UNIQUE REFERENCES customer,
  code         text NOT NULL UNIQUE,
  percent      numeric(9,6) NOT NULL CHECK (percent BETWEEN 0 AND 100),
  status       text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','active','blocked'))
);
CREATE TABLE campaign (
  id uuid PRIMARY KEY, code text NOT NULL UNIQUE, name text NOT NULL, created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE order_attribution (
  order_id      uuid PRIMARY KEY REFERENCES sales_order ON DELETE CASCADE,
  affiliate_id  uuid REFERENCES affiliate,
  campaign_id   uuid REFERENCES campaign,
  utm           jsonb NOT NULL DEFAULT '{}'
);

-- ---------- Звітність ----------
CREATE TABLE sales_daily (
  day            date NOT NULL,                         -- у часовому поясі магазину
  store_id       uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  vendor_id      uuid NOT NULL REFERENCES vendor,
  currency       currency_code NOT NULL,
  orders         int NOT NULL,
  units          quantity NOT NULL,
  net_minor      bigint NOT NULL,
  tax_minor      bigint NOT NULL,
  refunded_minor bigint NOT NULL,
  PRIMARY KEY (store_id, day, vendor_id, currency)
);
CREATE TABLE product_view_daily (
  day date NOT NULL, store_id uuid NOT NULL, product_id uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  views int NOT NULL, PRIMARY KEY (store_id, product_id, day)
);
CREATE TABLE search_query_daily (
  day date NOT NULL, store_id uuid NOT NULL, query text NOT NULL,
  searches int NOT NULL, zero_results int NOT NULL, PRIMARY KEY (store_id, day, query)
);

-- ---------- Імпорт ----------
CREATE TABLE import_map (                               -- повторний запуск оновлює, а не дублює
  source      text NOT NULL,                            -- 'opencart:shop1'
  entity      text NOT NULL,                            -- 'product'
  legacy_id   text NOT NULL,
  new_id      uuid NOT NULL,
  source_checksum  bytea NOT NULL,                      -- чи змінилося в OpenCart
  target_checksum  bytea NOT NULL,                      -- чи правили після імпорту в RustCart
  imported_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (source, entity, legacy_id)
);
