-- RustCart: кошик, чекаут, замовлення, оплата, доставка, повернення, документи

-- ---------- Кошик і чекаут ----------
CREATE TABLE cart (
  id           uuid PRIMARY KEY,
  store_id     uuid NOT NULL REFERENCES store,
  token_hash   bytea NOT NULL UNIQUE,                   -- не сесія: токен кошика не дає доступу до акаунта
  customer_id  uuid REFERENCES customer ON DELETE SET NULL,
  company_id   uuid REFERENCES company ON DELETE SET NULL,
  currency     currency_code NOT NULL REFERENCES currency,
  locale       locale_code NOT NULL,
  codes        text[] NOT NULL DEFAULT '{}',            -- введені промокоди
  version      int NOT NULL DEFAULT 1,
  created_at   timestamptz NOT NULL DEFAULT now(),
  updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX cart_abandoned ON cart (updated_at);
CREATE TABLE cart_line (
  id                    uuid PRIMARY KEY,
  cart_id               uuid NOT NULL REFERENCES cart ON DELETE CASCADE,
  variant_id            uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  qty                   quantity NOT NULL CHECK (qty > 0),
  modifiers             jsonb NOT NULL DEFAULT '[]',
  subscription_plan_id  uuid,
  fingerprint           bytea NOT NULL,                 -- варіант + модифікатори + план
  UNIQUE (cart_id, fingerprint)
);

CREATE TABLE checkout (
  id                uuid PRIMARY KEY,
  cart_id           uuid NOT NULL REFERENCES cart ON DELETE CASCADE,
  state             text NOT NULL DEFAULT 'open' CHECK (state IN ('open','completed','expired')),
  email             text,
  shipping_address  jsonb,
  billing_address   jsonb,
  shipping_choice   jsonb NOT NULL DEFAULT '{}',        -- по одному вибору на продавця
  payment_method    text,
  tenders           jsonb NOT NULL DEFAULT '[]',        -- подарункові картки, кредит магазину
  quote             jsonb,                              -- останній показаний розрахунок
  quote_hash        bytea,
  version           int NOT NULL DEFAULT 1,
  expires_at        timestamptz NOT NULL
);
CREATE UNIQUE INDEX checkout_open ON checkout (cart_id) WHERE state = 'open';

-- ---------- Доставка без зовнішніх служб і нарахування ----------
CREATE TABLE shipping_method (
  id                  uuid PRIMARY KEY,
  store_id            uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  vendor_id           uuid NOT NULL REFERENCES vendor ON DELETE CASCADE,
  kind                text NOT NULL CHECK (kind IN ('table','pickup','module')),
  module_id           text,
  label               jsonb NOT NULL,
  currency            currency_code NOT NULL REFERENCES currency,
  tax_class_id        uuid NOT NULL REFERENCES tax_class,
  prices_include_tax  boolean NOT NULL,
  conditions          jsonb NOT NULL DEFAULT '{}',      -- вага, сума, категорії, групи покупців
  position            int NOT NULL DEFAULT 0,
  enabled             boolean NOT NULL DEFAULT true,
  CHECK ((kind = 'module') = (module_id IS NOT NULL))
);
CREATE TABLE shipping_rate (                            -- flat, free, item, weight з OpenCart — рядки цієї таблиці
  id           uuid PRIMARY KEY,
  method_id    uuid NOT NULL REFERENCES shipping_method ON DELETE CASCADE,
  zone_id      uuid REFERENCES zone,                    -- NULL = решта світу
  basis        text NOT NULL CHECK (basis IN ('flat','weight_kg','subtotal','items')),
  from_value   numeric(20,6) NOT NULL DEFAULT 0 CHECK (from_value >= 0),
  base_amount  unit_amount NOT NULL CHECK (base_amount >= 0),
  per_unit     unit_amount NOT NULL DEFAULT 0 CHECK (per_unit >= 0),
  UNIQUE NULLS NOT DISTINCT (method_id, zone_id, basis, from_value)
);
CREATE TABLE charge_rule (
  id                  uuid PRIMARY KEY,
  store_id            uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  kind                text NOT NULL CHECK (kind IN ('handling','low_order','payment','other')),
  label               jsonb NOT NULL,
  conditions          jsonb NOT NULL DEFAULT '{}',
  currency            currency_code NOT NULL REFERENCES currency,
  amount              unit_amount NOT NULL DEFAULT 0,
  percent             numeric(9,6) NOT NULL DEFAULT 0,
  tax_class_id        uuid NOT NULL REFERENCES tax_class,
  prices_include_tax  boolean NOT NULL,
  enabled             boolean NOT NULL DEFAULT true
);

-- ---------- Замовлення ----------
CREATE TABLE order_status (                             -- власні статуси власника
  id        uuid PRIMARY KEY,
  code      text NOT NULL UNIQUE,
  label     jsonb NOT NULL,
  color     text NOT NULL DEFAULT '#888888',
  notify    boolean NOT NULL DEFAULT false,
  position  int NOT NULL DEFAULT 0
);

CREATE TABLE sales_order (
  id                  uuid PRIMARY KEY,
  number              text NOT NULL,
  store_id            uuid NOT NULL REFERENCES store,
  checkout_id         uuid UNIQUE REFERENCES checkout ON DELETE SET NULL,  -- один чекаут = одне замовлення
  source              text NOT NULL CHECK (source IN ('web','admin','api','subscription','quote','import')),
  customer_id         uuid REFERENCES customer ON DELETE SET NULL,
  company_id          uuid REFERENCES company,
  purchase_order_no   text,
  email               text NOT NULL,
  locale              locale_code NOT NULL,
  currency            currency_code NOT NULL REFERENCES currency,
  base_currency_rate  numeric(24,12) NOT NULL DEFAULT 1 CHECK (base_currency_rate > 0),
  state               text NOT NULL DEFAULT 'open'
                      CHECK (state IN ('awaiting_approval','open','completed','cancelled')),
  payment_status      text NOT NULL DEFAULT 'unpaid'
                      CHECK (payment_status IN ('unpaid','pending','authorized','partially_paid','paid','overpaid','partially_refunded','refunded')),
  fulfillment_status  text NOT NULL DEFAULT 'unfulfilled'
                      CHECK (fulfillment_status IN ('unfulfilled','partial','fulfilled','not_required')),
  status_id           uuid REFERENCES order_status,
  billing_address     jsonb NOT NULL,
  shipping_address    jsonb,
  net_minor           bigint NOT NULL CHECK (net_minor >= 0),
  tax_minor           bigint NOT NULL CHECK (tax_minor >= 0),
  total_minor         bigint NOT NULL,
  customer_ip         inet,
  tax_evidence        jsonb NOT NULL DEFAULT '[]',      -- докази місця покупця для цифрових товарів
  tax_exemption       jsonb,                            -- податковий номер, дата перевірки, підстава нульової ставки
  pricing_trace       jsonb NOT NULL DEFAULT '{}',      -- пояснення кожної копійки
  revision            int NOT NULL DEFAULT 1,
  payment_due_at      timestamptz,
  placed_at           timestamptz NOT NULL DEFAULT now(),
  UNIQUE (store_id, number),
  CHECK (total_minor = net_minor + tax_minor)
);
CREATE INDEX sales_order_list     ON sales_order (store_id, placed_at DESC, id);
CREATE INDEX sales_order_customer ON sales_order (customer_id, placed_at DESC);

ALTER TABLE stock_reservation
  ADD FOREIGN KEY (order_id) REFERENCES sales_order ON DELETE CASCADE;

-- Частина замовлення одного продавця. У звичайному магазині вона завжди одна.
CREATE TABLE sub_order (
  id                  uuid PRIMARY KEY,
  order_id            uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  vendor_id           uuid NOT NULL REFERENCES vendor,
  number              text NOT NULL,
  state               text NOT NULL DEFAULT 'open' CHECK (state IN ('open','completed','cancelled')),
  fulfillment_status  text NOT NULL DEFAULT 'unfulfilled'
                      CHECK (fulfillment_status IN ('unfulfilled','partial','fulfilled','not_required')),
  UNIQUE (order_id, vendor_id),
  UNIQUE (order_id, id)
);
CREATE INDEX sub_order_vendor ON sub_order (vendor_id, state);

CREATE TABLE order_line (
  id              uuid PRIMARY KEY,
  order_id        uuid NOT NULL,
  sub_order_id    uuid NOT NULL,
  variant_id      uuid REFERENCES variant ON DELETE SET NULL,
  product_kind    text NOT NULL,
  sku             text NOT NULL,
  name            text NOT NULL,
  options         jsonb NOT NULL DEFAULT '[]',          -- знімок назв опцій і модифікаторів
  qty             quantity NOT NULL CHECK (qty > 0),    -- скільки замовили; не змінюється
  cancelled_qty   quantity NOT NULL DEFAULT 0,          -- скільки з них скасовано; суми рядка вже без них
  unit_price      unit_amount NOT NULL,                 -- показана ціна за одиницю
  price_includes_tax boolean NOT NULL,
  discount_minor  bigint NOT NULL DEFAULT 0 CHECK (discount_minor >= 0),
  net_minor       bigint NOT NULL,
  tax_minor       bigint NOT NULL,
  gross_minor     bigint NOT NULL,
  position        int NOT NULL,
  UNIQUE (order_id, id),
  UNIQUE (sub_order_id, id),
  FOREIGN KEY (order_id, sub_order_id) REFERENCES sub_order (order_id, id) ON DELETE CASCADE,
  CHECK (cancelled_qty BETWEEN 0 AND qty),
  CHECK (gross_minor = net_minor + tax_minor)
);
CREATE INDEX order_line_order   ON order_line (order_id);
CREATE INDEX order_line_variant ON order_line (variant_id);

CREATE TABLE order_charge (                             -- доставка, пакування, комісія за спосіб оплати
  id            uuid PRIMARY KEY,
  order_id      uuid NOT NULL,
  sub_order_id  uuid NOT NULL,
  kind          text NOT NULL CHECK (kind IN ('shipping','handling','low_order','payment','other')),
  name          text NOT NULL,
  module_id     text,
  method        jsonb NOT NULL DEFAULT '{}',
  price_includes_tax boolean NOT NULL,
  net_minor     bigint NOT NULL,
  tax_minor     bigint NOT NULL,
  gross_minor   bigint NOT NULL,
  UNIQUE (order_id, id),
  UNIQUE (sub_order_id, id),
  FOREIGN KEY (order_id, sub_order_id) REFERENCES sub_order (order_id, id) ON DELETE CASCADE,
  CHECK (gross_minor = net_minor + tax_minor)
);
CREATE INDEX order_charge_order ON order_charge (order_id);

CREATE TABLE order_tax (
  id               uuid PRIMARY KEY,
  order_id         uuid NOT NULL,
  order_line_id    uuid,
  order_charge_id  uuid,
  name             text NOT NULL,
  jurisdiction     text NOT NULL,
  percent          numeric(9,6),
  base_minor       bigint NOT NULL,
  amount_minor     bigint NOT NULL,
  FOREIGN KEY (order_id, order_line_id)   REFERENCES order_line   (order_id, id) ON DELETE CASCADE,
  FOREIGN KEY (order_id, order_charge_id) REFERENCES order_charge (order_id, id) ON DELETE CASCADE,
  CHECK (num_nonnulls(order_line_id, order_charge_id) = 1)
);
CREATE INDEX order_tax_order ON order_tax (order_id);

CREATE TABLE order_discount (
  id             uuid PRIMARY KEY,
  order_id       uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  order_line_id  uuid REFERENCES order_line ON DELETE CASCADE,
  promotion_id   uuid REFERENCES promotion ON DELETE SET NULL,
  code           text,
  label          text NOT NULL,
  amount_minor   bigint NOT NULL CHECK (amount_minor > 0)
);

CREATE TABLE order_event (                              -- стрічка історії
  id                uuid PRIMARY KEY,
  order_id          uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  kind              text NOT NULL,
  customer_visible  boolean NOT NULL DEFAULT false,     -- службові нотатки покупець не бачить за замовчуванням
  message           text NOT NULL DEFAULT '',
  data              jsonb NOT NULL DEFAULT '{}',
  actor             text NOT NULL,
  at                timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX order_event_order ON order_event (order_id, at);

-- Інваріанти на COMMIT: заголовок = сума рядків і нарахувань; податок рядка = сума його розкладки.
CREATE FUNCTION check_order_total() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE ids uuid[]; oid uuid; o sales_order; n bigint; t bigint;
BEGIN
  IF TG_TABLE_NAME = 'sales_order' THEN ids := ARRAY[NEW.id];
  ELSIF TG_OP = 'INSERT' THEN ids := ARRAY[NEW.order_id];
  ELSIF TG_OP = 'DELETE' THEN ids := ARRAY[OLD.order_id];
  ELSE ids := ARRAY[OLD.order_id, NEW.order_id];
  END IF;
  FOREACH oid IN ARRAY ids LOOP
    SELECT * INTO o FROM sales_order WHERE id = oid;
    CONTINUE WHEN NOT FOUND OR o.source = 'import';
    SELECT coalesce(sum(x.net_minor),0), coalesce(sum(x.tax_minor),0) INTO n, t
    FROM (SELECT net_minor, tax_minor FROM order_line   WHERE order_id = oid
          UNION ALL
          SELECT net_minor, tax_minor FROM order_charge WHERE order_id = oid) x;
    IF o.net_minor <> n OR o.tax_minor <> t THEN
      RAISE EXCEPTION 'order % does not add up: header net/tax %/%, lines %/%', oid, o.net_minor, o.tax_minor, n, t
        USING ERRCODE = 'check_violation';
    END IF;
    IF EXISTS (
      SELECT 1 FROM (SELECT id, tax_minor FROM order_line   WHERE order_id = oid
                     UNION ALL
                     SELECT id, tax_minor FROM order_charge WHERE order_id = oid) x
      LEFT JOIN (SELECT coalesce(order_line_id, order_charge_id) AS id, sum(amount_minor) AS amount
                 FROM order_tax WHERE order_id = oid GROUP BY 1) y USING (id)
      WHERE x.tax_minor <> coalesce(y.amount, 0)) THEN
      RAISE EXCEPTION 'order % tax breakdown does not match its lines', oid USING ERRCODE = 'check_violation';
    END IF;
  END LOOP;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER order_total_header AFTER INSERT OR UPDATE ON sales_order
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();
CREATE CONSTRAINT TRIGGER order_total_line AFTER INSERT OR UPDATE OR DELETE ON order_line
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();
CREATE CONSTRAINT TRIGGER order_total_charge AFTER INSERT OR UPDATE OR DELETE ON order_charge
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();
CREATE CONSTRAINT TRIGGER order_total_tax AFTER INSERT OR UPDATE OR DELETE ON order_tax
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();

-- Застосування акції. Повторне звільнення нічого не робить, тому лічильник не «втікає».
CREATE TABLE promotion_redemption (
  order_id      uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  promotion_id  uuid NOT NULL REFERENCES promotion,
  code_id       uuid REFERENCES promotion_code,
  customer_key  text NOT NULL,
  state         text NOT NULL DEFAULT 'applied' CHECK (state IN ('applied','released')),
  PRIMARY KEY (order_id, promotion_id)
);
CREATE FUNCTION count_redemption() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE d int; u int; lim int;
BEGIN
  IF TG_OP = 'INSERT' THEN d := (NEW.state = 'applied')::int;
  ELSE d := (NEW.state = 'applied')::int - (OLD.state = 'applied')::int;
  END IF;
  IF d = 0 THEN RETURN NULL; END IF;
  UPDATE promotion SET used_total = used_total + d WHERE id = NEW.promotion_id RETURNING limit_per_customer INTO lim;
  UPDATE promotion_code SET used_total = used_total + d WHERE id = NEW.code_id;
  IF d > 0 THEN
    INSERT INTO promotion_usage AS pu (promotion_id, customer_key, used) VALUES (NEW.promotion_id, NEW.customer_key, 1)
      ON CONFLICT (promotion_id, customer_key) DO UPDATE SET used = pu.used + 1 RETURNING used INTO u;
    IF lim IS NOT NULL AND u > lim THEN
      RAISE EXCEPTION 'promotion_customer_limit' USING ERRCODE = 'check_violation', CONSTRAINT = 'promotion_customer_limit';
    END IF;
  ELSE
    UPDATE promotion_usage SET used = used - 1 WHERE promotion_id = NEW.promotion_id AND customer_key = NEW.customer_key;
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER promotion_count AFTER INSERT OR UPDATE OF state ON promotion_redemption
  FOR EACH ROW EXECUTE FUNCTION count_redemption();

-- ---------- Оплата ----------
CREATE TABLE payment (
  id                  uuid PRIMARY KEY,
  order_id            uuid NOT NULL REFERENCES sales_order,
  module_id           text NOT NULL,                    -- 'core.cod', 'core.gift_card', 'rustcart.stripe'
  method              text NOT NULL,
  purpose             text NOT NULL DEFAULT 'order' CHECK (purpose IN ('order','setup')),  -- setup: лише зберегти картку
  provider_ref        text,
  currency            currency_code NOT NULL REFERENCES currency,
  amount_minor        bigint NOT NULL,
  -- Суми нижче рахує лише тригер із payment_transaction. Модуль і код їх не пишуть.
  authorized_minor    bigint NOT NULL DEFAULT 0 CHECK (authorized_minor >= 0),
  captured_minor      bigint NOT NULL DEFAULT 0 CHECK (captured_minor >= 0),
  refunded_minor      bigint NOT NULL DEFAULT 0 CHECK (refunded_minor >= 0),
  charged_back_minor  bigint NOT NULL DEFAULT 0,
  state               text NOT NULL DEFAULT 'created'
                      CHECK (state IN ('created','action_required','pending','authorized','captured','failed','cancelled')),
  version             int NOT NULL DEFAULT 1,
  created_at          timestamptz NOT NULL DEFAULT now(),
  CHECK (amount_minor > 0 OR (purpose = 'setup' AND amount_minor = 0))
);
CREATE UNIQUE INDEX payment_provider_ref ON payment (module_id, provider_ref) WHERE provider_ref IS NOT NULL;
CREATE INDEX payment_order ON payment (order_id);
CREATE INDEX payment_reconcile ON payment (created_at) WHERE state IN ('created','action_required','pending');

-- ---------- Повернення коштів: що саме, за який рядок і якого продавця ----------
CREATE TABLE refund (
  id            uuid PRIMARY KEY,
  order_id      uuid NOT NULL,
  sub_order_id  uuid NOT NULL,
  return_id     uuid,                                   -- NULL = без повернення товару
  payment_id    uuid REFERENCES payment,                -- NULL = на кредит магазину
  state         text NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','succeeded','failed','cancelled')),
  reason        text NOT NULL DEFAULT '',
  net_minor     bigint NOT NULL CHECK (net_minor >= 0),
  tax_minor     bigint NOT NULL CHECK (tax_minor >= 0),
  gross_minor   bigint NOT NULL CHECK (gross_minor > 0),
  created_by    text NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (sub_order_id, id),
  FOREIGN KEY (order_id, sub_order_id) REFERENCES sub_order (order_id, id),
  CHECK (gross_minor = net_minor + tax_minor)
);
CREATE TABLE refund_line (
  id               uuid PRIMARY KEY,
  refund_id        uuid NOT NULL,
  sub_order_id     uuid NOT NULL,
  order_line_id    uuid,
  order_charge_id  uuid,                                -- повернення доставки
  qty              quantity NOT NULL DEFAULT 0 CHECK (qty >= 0),
  net_minor        bigint NOT NULL,
  tax_minor        bigint NOT NULL,
  FOREIGN KEY (sub_order_id, refund_id)       REFERENCES refund       (sub_order_id, id) ON DELETE CASCADE,
  FOREIGN KEY (sub_order_id, order_line_id)   REFERENCES order_line   (sub_order_id, id),
  FOREIGN KEY (sub_order_id, order_charge_id) REFERENCES order_charge (sub_order_id, id),
  CHECK (num_nonnulls(order_line_id, order_charge_id) = 1)
);

CREATE TABLE payment_transaction (                      -- журнал операцій: єдине джерело сум
  id               uuid PRIMARY KEY,
  payment_id       uuid NOT NULL REFERENCES payment,
  refund_id        uuid REFERENCES refund,
  origin           text NOT NULL CHECK (origin IN ('core','provider')),  -- ми ініціювали чи провайдер повідомив
  kind             text NOT NULL CHECK (kind IN ('authorize','capture','refund','void','chargeback','chargeback_reversal')),
  state            text NOT NULL CHECK (state IN ('pending','succeeded','failed')),
  amount_minor     bigint NOT NULL CHECK (amount_minor >= 0),
  provider_ref     text,
  idempotency_key  text UNIQUE,
  error            text,
  occurred_at      timestamptz NOT NULL DEFAULT now(),
  CHECK (origin = 'provider' OR idempotency_key IS NOT NULL)
);
CREATE UNIQUE INDEX payment_transaction_ref ON payment_transaction (payment_id, kind, provider_ref) WHERE provider_ref IS NOT NULL;

-- Наші команди не можуть списати чи повернути зайве. Факти від провайдера записуються завжди:
-- переплата чи повернення з його кабінету — це правда, з якою треба працювати.
CREATE FUNCTION apply_payment_transaction() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE p payment; s record;
BEGIN
  IF TG_OP = 'UPDATE' AND OLD.state <> 'pending' AND NEW.state = 'pending' THEN
    RAISE EXCEPTION 'settled transaction cannot become pending again' USING ERRCODE = 'restrict_violation';
  END IF;
  SELECT * INTO p FROM payment WHERE id = NEW.payment_id FOR UPDATE;
  SELECT coalesce(sum(amount_minor) FILTER (WHERE kind = 'authorize' AND state = 'succeeded'), 0) AS authorized,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'capture'   AND state = 'succeeded'), 0) AS captured,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'capture'   AND state <> 'failed'),   0) AS capture_open,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'refund'    AND state = 'succeeded'), 0) AS refunded,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'refund'    AND state <> 'failed'),   0) AS refund_open,
         coalesce(sum(CASE kind WHEN 'chargeback' THEN amount_minor WHEN 'chargeback_reversal' THEN -amount_minor END)
                  FILTER (WHERE state = 'succeeded'), 0) AS charged_back
    INTO s FROM payment_transaction WHERE payment_id = NEW.payment_id;
  IF NEW.origin = 'core' AND NEW.state = 'pending' THEN
    IF NEW.kind = 'capture' AND s.capture_open > p.amount_minor THEN
      RAISE EXCEPTION 'capture exceeds payment amount' USING ERRCODE = 'check_violation';
    ELSIF NEW.kind = 'refund' AND s.refund_open > s.captured THEN
      RAISE EXCEPTION 'refund exceeds captured amount' USING ERRCODE = 'check_violation';
    END IF;
  END IF;
  UPDATE payment SET authorized_minor = s.authorized, captured_minor = s.captured, refunded_minor = s.refunded,
                     charged_back_minor = s.charged_back, version = version + 1
   WHERE id = NEW.payment_id;
  RETURN NULL;
END $$;
CREATE TRIGGER payment_apply AFTER INSERT OR UPDATE ON payment_transaction
  FOR EACH ROW EXECUTE FUNCTION apply_payment_transaction();

-- Вхідні вебхуки: спершу зберегти, потім перевірити й обробити. external_id стає відомий після перевірки.
CREATE TABLE provider_event (
  id            uuid PRIMARY KEY,
  module_id     text NOT NULL,
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  vendor_id     uuid REFERENCES vendor ON DELETE CASCADE,
  external_id   text,
  headers       jsonb NOT NULL,
  query         text NOT NULL DEFAULT '',
  body          bytea NOT NULL CHECK (octet_length(body) <= 1048576),
  state         text NOT NULL DEFAULT 'received' CHECK (state IN ('received','verified','processed','duplicate','rejected')),
  received_at   timestamptz NOT NULL DEFAULT now(),
  processed_at  timestamptz
);
CREATE UNIQUE INDEX provider_event_once ON provider_event (module_id, store_id, vendor_id, external_id) NULLS NOT DISTINCT
  WHERE external_id IS NOT NULL AND state IN ('verified','processed');
CREATE INDEX provider_event_todo ON provider_event (received_at) WHERE state IN ('received','verified');

CREATE TABLE saved_payment_method (
  id            uuid PRIMARY KEY,
  customer_id   uuid NOT NULL REFERENCES customer ON DELETE CASCADE,
  module_id     text NOT NULL,
  key_id        text NOT NULL,
  nonce         bytea NOT NULL,
  token_cipher  bytea NOT NULL,                         -- токен провайдера, ніколи не номер картки
  display       jsonb NOT NULL,                         -- {"brand":"visa","last4":"4242","exp":"2029-04"}
  created_at    timestamptz NOT NULL DEFAULT now()
);

-- ---------- Відвантаження ----------
CREATE TABLE shipment (
  id            uuid PRIMARY KEY,
  sub_order_id  uuid NOT NULL REFERENCES sub_order,
  location_id   uuid REFERENCES stock_location,
  module_id     text,
  tracking_no   text,
  tracking_url  text,
  state         text NOT NULL DEFAULT 'draft'
                CHECK (state IN ('draft','label_created','in_transit','delivered','failed','returned','cancelled')),
  label_media_id uuid REFERENCES media,
  shipped_at    timestamptz,
  delivered_at  timestamptz,
  UNIQUE (sub_order_id, id)
);
CREATE INDEX shipment_active ON shipment (module_id, state) WHERE state IN ('label_created','in_transit');
CREATE TABLE shipment_line (
  shipment_id    uuid NOT NULL,
  sub_order_id   uuid NOT NULL,                         -- складені ключі не пустять рядок іншого продавця
  order_line_id  uuid NOT NULL,
  qty            quantity NOT NULL CHECK (qty > 0),
  refused_qty    quantity NOT NULL DEFAULT 0,           -- покупець не забрав частину посилки
  PRIMARY KEY (shipment_id, order_line_id),
  FOREIGN KEY (sub_order_id, shipment_id)   REFERENCES shipment   (sub_order_id, id) ON DELETE CASCADE,
  FOREIGN KEY (sub_order_id, order_line_id) REFERENCES order_line (sub_order_id, id),
  CHECK (refused_qty BETWEEN 0 AND qty)
);

-- ---------- Повернення ----------
CREATE TABLE return_reason (id uuid PRIMARY KEY, label jsonb NOT NULL, position int NOT NULL DEFAULT 0);
CREATE TABLE return_request (
  id            uuid PRIMARY KEY,
  number        text NOT NULL UNIQUE,
  sub_order_id  uuid NOT NULL REFERENCES sub_order,
  state         text NOT NULL DEFAULT 'requested'
                CHECK (state IN ('requested','approved','rejected','in_transit','received','resolved','cancelled')),
  customer_note text NOT NULL DEFAULT '',
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (sub_order_id, id)
);
ALTER TABLE refund ADD FOREIGN KEY (sub_order_id, return_id) REFERENCES return_request (sub_order_id, id);
CREATE TABLE return_line (
  return_id       uuid NOT NULL,
  sub_order_id    uuid NOT NULL,
  order_line_id   uuid NOT NULL,
  qty             quantity NOT NULL CHECK (qty > 0),
  reason_id       uuid REFERENCES return_reason,
  opened          boolean,
  resolution      text CHECK (resolution IN ('refund','store_credit','exchange','repair','none')),
  restock         boolean,
  PRIMARY KEY (return_id, order_line_id),
  FOREIGN KEY (sub_order_id, return_id)     REFERENCES return_request (sub_order_id, id) ON DELETE CASCADE,
  FOREIGN KEY (sub_order_id, order_line_id) REFERENCES order_line     (sub_order_id, id)
);

-- Не відвантажити й не повернути більше, ніж замовлено. Блокування рядка серіалізує паралельні заявки.
CREATE FUNCTION check_line_quantities() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE lid uuid; l order_line; shipped numeric; returned numeric;
BEGIN
  IF TG_TABLE_NAME = 'order_line' THEN lid := NEW.id; ELSE lid := NEW.order_line_id; END IF;
  SELECT * INTO l FROM order_line WHERE id = lid FOR UPDATE;
  IF NOT FOUND THEN RETURN NULL; END IF;
  SELECT coalesce(sum(sl.qty - sl.refused_qty), 0) INTO shipped
    FROM shipment_line sl JOIN shipment s ON s.id = sl.shipment_id
   WHERE sl.order_line_id = lid AND s.state NOT IN ('cancelled','failed','returned');
  SELECT coalesce(sum(rl.qty), 0) INTO returned
    FROM return_line rl JOIN return_request rr ON rr.id = rl.return_id
   WHERE rl.order_line_id = lid AND rr.state NOT IN ('rejected','cancelled');
  IF shipped > l.qty - l.cancelled_qty THEN
    RAISE EXCEPTION 'line % shipped more than ordered', lid USING ERRCODE = 'check_violation';
  ELSIF returned > l.qty THEN
    RAISE EXCEPTION 'line % returned more than ordered', lid USING ERRCODE = 'check_violation';
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER shipment_line_qty AFTER INSERT OR UPDATE ON shipment_line
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_line_quantities();
CREATE CONSTRAINT TRIGGER return_line_qty AFTER INSERT OR UPDATE ON return_line
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_line_quantities();
CREATE CONSTRAINT TRIGGER order_line_qty AFTER UPDATE OF cancelled_qty ON order_line
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_line_quantities();

-- ---------- Документи з неперервною нумерацією ----------
CREATE TABLE number_series (
  code   text PRIMARY KEY,                              -- 'store-ua:invoice:2027'
  next   bigint NOT NULL DEFAULT 1 CHECK (next > 0)
);
CREATE TABLE document (
  id          uuid PRIMARY KEY,
  order_id    uuid NOT NULL REFERENCES sales_order,
  vendor_id   uuid NOT NULL REFERENCES vendor,
  kind        text NOT NULL CHECK (kind IN ('invoice','credit_note','packing_slip','receipt')),
  series      text REFERENCES number_series,
  number      bigint,
  snapshot    jsonb NOT NULL,                           -- дані документа на момент видачі
  media_id    uuid REFERENCES media,
  issued_at   timestamptz NOT NULL DEFAULT now(),
  UNIQUE (series, number)
);
