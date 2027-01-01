-- Orders: where a store delivers and how it is paid, the order itself, what is promised to it and what has been sent.

-- ---------- How a store sells ----------
ALTER TABLE store
  -- Countries without rates of their own: the tax of the store's country, or none.
  ADD COLUMN tax_abroad    text NOT NULL DEFAULT 'home'   CHECK (tax_abroad IN ('home','none')),
  -- Where the tax is another one: the customer pays the same, or the same is left without the tax.
  ADD COLUMN price_abroad  text NOT NULL DEFAULT 'price'  CHECK (price_abroad IN ('price','net')),
  ADD COLUMN ask_phone     text NOT NULL DEFAULT 'needed' CHECK (ask_phone IN ('needed','optional','no')),
  ADD COLUMN terms_page    uuid REFERENCES content_entry ON DELETE SET NULL,  -- nobody buys without agreeing to it
  ADD COLUMN order_prefix  text NOT NULL DEFAULT '' CHECK (length(order_prefix) <= 20),
  ADD COLUMN selling_version int NOT NULL DEFAULT 1;    -- of all this together with the three tables below

CREATE TABLE shipping_method (
  id            uuid PRIMARY KEY,
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  vendor_id     uuid NOT NULL REFERENCES vendor,
  kind          text NOT NULL CHECK (kind IN ('address','branch','pickup')),  -- to the door, to a post office, nowhere
  label         jsonb NOT NULL,                         -- by languages
  note          jsonb NOT NULL DEFAULT '{}',            -- how long it takes, or where to come
  tax_class_id  uuid NOT NULL REFERENCES tax_class,
  tariff        jsonb NOT NULL,                         -- rc_domain::quote::terms::Tariff
  conditions    jsonb NOT NULL DEFAULT '{}',            -- rc_domain::quote::terms::When
  enabled       boolean NOT NULL DEFAULT true,
  position      int NOT NULL DEFAULT 0
);
CREATE INDEX shipping_method_store ON shipping_method (store_id, position);

CREATE TABLE payment_method (
  id            uuid PRIMARY KEY,
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  kind          text NOT NULL CHECK (kind IN ('cod','invoice')),
  label         jsonb NOT NULL,
  note          jsonb NOT NULL DEFAULT '{}',            -- before the order
  instructions  jsonb NOT NULL DEFAULT '{}',            -- after it: the bank account
  conditions    jsonb NOT NULL DEFAULT '{}',
  hold_days     int CHECK (hold_days BETWEEN 1 AND 365),  -- an order that is not paid by then is cancelled; NULL: never
  enabled       boolean NOT NULL DEFAULT true,
  position      int NOT NULL DEFAULT 0
);
CREATE INDEX payment_method_store ON payment_method (store_id, position);

CREATE TABLE charge_rule (                              -- packing, a small order, a way to pay that costs money
  id            uuid PRIMARY KEY,
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  label         jsonb NOT NULL,
  rule          jsonb NOT NULL,                         -- rc_domain::quote::terms::Extra
  tax_class_id  uuid NOT NULL REFERENCES tax_class,
  enabled       boolean NOT NULL DEFAULT true,
  position      int NOT NULL DEFAULT 0
);
CREATE INDEX charge_rule_store ON charge_rule (store_id, position);

-- ---------- The order ----------
CREATE TABLE number_series (
  code  text PRIMARY KEY,                               -- 'order:<store>'
  next  bigint NOT NULL CHECK (next > 0)
);

-- A copy and not a reference: whatever happens to the product later, the order stays as it was.
CREATE TABLE sales_order (
  id                  uuid PRIMARY KEY,
  number              text NOT NULL,
  store_id            uuid NOT NULL REFERENCES store,
  source              text NOT NULL CHECK (source IN ('web','admin','api','subscription','quote','import')),
  email               text NOT NULL,
  phone               text NOT NULL DEFAULT '',
  locale              locale_code NOT NULL,             -- letters go in it
  currency            currency_code NOT NULL REFERENCES currency,
  state               text NOT NULL DEFAULT 'open' CHECK (state IN ('awaiting_approval','open','completed','cancelled')),
  payment_status      text NOT NULL DEFAULT 'unpaid'
                      CHECK (payment_status IN ('unpaid','pending','authorized','partially_paid','paid','overpaid','partially_refunded','refunded')),
  fulfillment_status  text NOT NULL DEFAULT 'unfulfilled' CHECK (fulfillment_status IN ('unfulfilled','partial','fulfilled','not_required')),
  address             jsonb NOT NULL,                   -- rc_app::order::Address
  comment             text NOT NULL DEFAULT '',         -- of the customer
  shipping_method_id  uuid,                             -- may be gone: the order has copies of all it needs, and the owner
  payment_method_id   uuid,                             -- does not wait until a hundred thousand old ones are rewritten
  shipping_note       jsonb NOT NULL DEFAULT '{}',      -- where to come, by languages; only for a pickup
  prices_include_tax  boolean NOT NULL,                 -- how the customer has seen them
  net_minor           bigint NOT NULL CHECK (net_minor >= 0),
  tax_minor           bigint NOT NULL CHECK (tax_minor >= 0),
  total_minor         bigint NOT NULL,
  customer_ip         inet,                             -- forgotten after a while
  search_text         text NOT NULL DEFAULT '',         -- the number, the name, the address of mail and the phone
  payment_due_at      timestamptz,
  placed_at           timestamptz NOT NULL DEFAULT now(),
  updated_at          timestamptz NOT NULL DEFAULT now(),
  version             int NOT NULL DEFAULT 1,
  UNIQUE (store_id, number),
  CHECK (total_minor = net_minor + tax_minor)
);
CREATE INDEX sales_order_list   ON sales_order (placed_at DESC, id DESC);
CREATE INDEX sales_order_open   ON sales_order (placed_at DESC, id DESC) WHERE state = 'open';
CREATE INDEX sales_order_due    ON sales_order (payment_due_at) WHERE state = 'open' AND payment_due_at IS NOT NULL;
CREATE INDEX sales_order_email  ON sales_order (lower(email), placed_at DESC);
CREATE INDEX sales_order_search ON sales_order USING gin (search_text gin_trgm_ops);
CREATE INDEX sales_order_ip     ON sales_order (placed_at) WHERE customer_ip IS NOT NULL;

-- A cart that has become an order leads to it: pressing the button twice makes one order.
ALTER TABLE cart ADD COLUMN order_id uuid UNIQUE REFERENCES sales_order ON DELETE CASCADE;
CREATE TABLE checkout (                                 -- what has been typed so far; forgotten in a day
  cart_id     uuid PRIMARY KEY REFERENCES cart ON DELETE CASCADE,
  form        jsonb NOT NULL,
  updated_at  timestamptz NOT NULL DEFAULT now()
);

-- What one vendor sends. In a usual store there is always one.
CREATE TABLE sub_order (
  id         uuid PRIMARY KEY,
  order_id   uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  vendor_id  uuid NOT NULL REFERENCES vendor,
  UNIQUE (order_id, vendor_id),
  UNIQUE (order_id, id)
);
CREATE INDEX sub_order_vendor ON sub_order (vendor_id);

CREATE TABLE order_line (
  id              uuid PRIMARY KEY,
  order_id        uuid NOT NULL,
  sub_order_id    uuid NOT NULL,
  variant_id      uuid NOT NULL REFERENCES variant,     -- what has been sold goes to the archive and not away
  product_kind    text NOT NULL,
  sku             text NOT NULL,
  name            text NOT NULL,
  options         jsonb NOT NULL DEFAULT '[]',          -- [{"name": "Color", "value": "Red"}] in the language of the order
  qty             quantity NOT NULL CHECK (qty > 0),
  unit_price      unit_amount NOT NULL,                 -- as it was shown
  discount_minor  bigint NOT NULL DEFAULT 0 CHECK (discount_minor >= 0),
  net_minor       bigint NOT NULL CHECK (net_minor >= 0),
  tax_minor       bigint NOT NULL CHECK (tax_minor >= 0),
  gross_minor     bigint NOT NULL,
  weight_g        numeric(14,3),
  position        int NOT NULL,
  UNIQUE (order_id, id),
  UNIQUE (sub_order_id, id),
  FOREIGN KEY (order_id, sub_order_id) REFERENCES sub_order (order_id, id) ON DELETE CASCADE,
  CHECK (gross_minor = net_minor + tax_minor)
);
CREATE INDEX order_line_order   ON order_line (order_id);
CREATE INDEX order_line_variant ON order_line (variant_id);

CREATE TABLE order_charge (                             -- delivery, packing, a way to pay
  id              uuid PRIMARY KEY,
  order_id        uuid NOT NULL,
  sub_order_id    uuid NOT NULL,
  kind            text NOT NULL CHECK (kind IN ('shipping','handling','low_order','payment','other')),
  name            text NOT NULL,
  discount_minor  bigint NOT NULL DEFAULT 0 CHECK (discount_minor >= 0),
  net_minor       bigint NOT NULL CHECK (net_minor >= 0),
  tax_minor       bigint NOT NULL CHECK (tax_minor >= 0),
  gross_minor     bigint NOT NULL,
  position        int NOT NULL,
  UNIQUE (order_id, id),
  UNIQUE (sub_order_id, id),
  FOREIGN KEY (order_id, sub_order_id) REFERENCES sub_order (order_id, id) ON DELETE CASCADE,
  CHECK (gross_minor = net_minor + tax_minor)
);
CREATE INDEX order_charge_order ON order_charge (order_id);

CREATE TABLE order_tax (                                -- from what each tax is made up
  id               uuid PRIMARY KEY,
  order_id         uuid NOT NULL,
  order_line_id    uuid,
  order_charge_id  uuid,
  name             text NOT NULL,
  country          country_code,
  percent          numeric(9,6) NOT NULL,
  base_minor       bigint NOT NULL,
  amount_minor     bigint NOT NULL,
  FOREIGN KEY (order_id, order_line_id)   REFERENCES order_line   (order_id, id) ON DELETE CASCADE,
  FOREIGN KEY (order_id, order_charge_id) REFERENCES order_charge (order_id, id) ON DELETE CASCADE,
  CHECK (num_nonnulls(order_line_id, order_charge_id) = 1)
);
CREATE INDEX order_tax_order ON order_tax (order_id);

CREATE TABLE order_discount (
  id            uuid PRIMARY KEY,
  order_id      uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  promotion_id  uuid REFERENCES promotion ON DELETE SET NULL,
  code          text,
  label         text NOT NULL,
  amount_minor  bigint NOT NULL CHECK (amount_minor > 0),
  position      int NOT NULL
);
CREATE INDEX order_discount_order ON order_discount (order_id);

CREATE TABLE order_event (                              -- what has happened to it
  id                uuid PRIMARY KEY,
  order_id          uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  kind              text NOT NULL,
  customer_visible  boolean NOT NULL DEFAULT false,
  message           text NOT NULL DEFAULT '',
  data              jsonb NOT NULL DEFAULT '{}',
  actor             text NOT NULL,                      -- 'staff:<id>', 'api:<id>', 'customer', 'system'
  at                timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX order_event_order ON order_event (order_id, at, id);

-- On COMMIT: an order is the sum of its lines and charges, and the tax of each is the sum of its parts.
CREATE FUNCTION check_order_total() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE ids uuid[]; oid uuid; o sales_order; n bigint; t bigint; header boolean := TG_TABLE_NAME = 'sales_order';
BEGIN
  IF header THEN ids := ARRAY[NEW.id];
  ELSIF TG_OP = 'INSERT' THEN ids := ARRAY[NEW.order_id];
  ELSIF TG_OP = 'DELETE' THEN ids := ARRAY[OLD.order_id];
  ELSE ids := ARRAY[OLD.order_id, NEW.order_id];
  END IF;
  FOREACH oid IN ARRAY ids LOOP
    -- If the header has been written by the same transaction, its own trigger looks at the whole order, and an order of
    -- two hundred lines is not added up two hundred times.
    SELECT * INTO o FROM sales_order WHERE id = oid AND (header OR xmin <> pg_current_xact_id()::xid);
    CONTINUE WHEN NOT FOUND OR o.source = 'import';
    SELECT coalesce(sum(x.net_minor),0), coalesce(sum(x.tax_minor),0) INTO n, t
    FROM (SELECT net_minor, tax_minor FROM order_line   WHERE order_id = oid
          UNION ALL
          SELECT net_minor, tax_minor FROM order_charge WHERE order_id = oid) x;
    IF o.net_minor <> n OR o.tax_minor <> t THEN
      RAISE EXCEPTION 'order % does not add up: header net/tax %/%, lines %/%', oid, o.net_minor, o.tax_minor, n, t
        USING ERRCODE = 'check_violation', CONSTRAINT = 'order_adds_up';
    END IF;
    IF EXISTS (
      SELECT 1 FROM (SELECT id, tax_minor FROM order_line   WHERE order_id = oid
                     UNION ALL
                     SELECT id, tax_minor FROM order_charge WHERE order_id = oid) x
      LEFT JOIN (SELECT coalesce(order_line_id, order_charge_id) AS id, sum(amount_minor) AS amount
                 FROM order_tax WHERE order_id = oid GROUP BY 1) y USING (id)
      WHERE x.tax_minor <> coalesce(y.amount, 0)) THEN
      RAISE EXCEPTION 'order % tax breakdown does not match its lines', oid USING ERRCODE = 'check_violation', CONSTRAINT = 'order_tax_adds_up';
    END IF;
  END LOOP;
  RETURN NULL;
END $$;
-- After any change of the header: the triggers of lines leave the order to it.
CREATE CONSTRAINT TRIGGER order_total_header AFTER INSERT OR UPDATE ON sales_order
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();
CREATE CONSTRAINT TRIGGER order_total_line AFTER INSERT OR UPDATE OR DELETE ON order_line
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();
CREATE CONSTRAINT TRIGGER order_total_charge AFTER INSERT OR UPDATE OR DELETE ON order_charge
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();
CREATE CONSTRAINT TRIGGER order_total_tax AFTER INSERT OR UPDATE OR DELETE ON order_tax
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_order_total();

-- ---------- Used promotions ----------
CREATE TABLE promotion_usage (                          -- written only by the trigger below
  promotion_id  uuid NOT NULL REFERENCES promotion ON DELETE CASCADE,
  customer_key  text NOT NULL,                          -- a hash of the address of mail
  used          int NOT NULL CHECK (used >= 0),
  PRIMARY KEY (promotion_id, customer_key)
);
CREATE TABLE promotion_redemption (
  order_id      uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  promotion_id  uuid NOT NULL REFERENCES promotion,
  code_id       uuid REFERENCES promotion_code ON DELETE SET NULL,  -- the owner gives the word to another promotion
  customer_key  text NOT NULL,
  state         text NOT NULL DEFAULT 'applied' CHECK (state IN ('applied','released')),
  PRIMARY KEY (order_id, promotion_id)
);
CREATE INDEX promotion_redemption_promotion ON promotion_redemption (promotion_id);
CREATE INDEX promotion_redemption_code ON promotion_redemption (code_id) WHERE code_id IS NOT NULL;
-- Releasing twice changes nothing, so the counter cannot run away.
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
    IF u > lim THEN
      RAISE EXCEPTION 'promotion_customer_limit' USING ERRCODE = 'check_violation', CONSTRAINT = 'promotion_customer_limit';
    END IF;
  ELSE
    UPDATE promotion_usage SET used = used - 1 WHERE promotion_id = NEW.promotion_id AND customer_key = NEW.customer_key;
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER promotion_count AFTER INSERT OR UPDATE OF state ON promotion_redemption
  FOR EACH ROW EXECUTE FUNCTION count_redemption();

-- ---------- What is promised ----------
-- As in 0011, but an old promise may be written down too: when somebody begins to count goods, orders that wait for them
-- are already there, and a shortage is the truth.
CREATE OR REPLACE FUNCTION guard_oversell() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE before quantity := 0;
BEGIN
  IF TG_OP = 'UPDATE' THEN before := OLD.reserved; END IF;
  IF NEW.reserved > before AND NEW.on_hand - NEW.reserved < -NEW.backorder_limit
     AND coalesce(current_setting('rustcart.old_promise', true), '') <> 'on' THEN
    RAISE EXCEPTION 'no_oversell: variant % at %', NEW.variant_id, NEW.location_id
      USING ERRCODE = 'check_violation', CONSTRAINT = 'no_oversell';
  END IF;
  RETURN NEW;
END $$;
-- Only what is held now: a row goes away when its goods are sent or the order is cancelled, so neither can happen twice.
CREATE TABLE stock_reservation (
  order_line_id  uuid NOT NULL REFERENCES order_line,
  location_id    uuid NOT NULL,
  variant_id     uuid NOT NULL,
  qty            quantity NOT NULL CHECK (qty > 0),
  PRIMARY KEY (order_line_id, location_id),
  FOREIGN KEY (variant_id, location_id) REFERENCES stock_level
);
CREATE INDEX stock_reservation_level ON stock_reservation (variant_id, location_id);
-- So `reserved` is always the sum of these rows.
CREATE FUNCTION count_reservation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  -- In one step: taking all of it back and promising a part again would look like a new promise, and when there are
  -- fewer goods than promised it would be refused.
  IF TG_OP = 'UPDATE' AND (NEW.variant_id, NEW.location_id) = (OLD.variant_id, OLD.location_id) THEN
    UPDATE stock_level SET reserved = reserved - OLD.qty + NEW.qty WHERE variant_id = NEW.variant_id AND location_id = NEW.location_id;
    RETURN NULL;
  END IF;
  IF TG_OP <> 'INSERT' THEN
    UPDATE stock_level SET reserved = reserved - OLD.qty WHERE variant_id = OLD.variant_id AND location_id = OLD.location_id;
  END IF;
  IF TG_OP <> 'DELETE' THEN
    UPDATE stock_level SET reserved = reserved + NEW.qty WHERE variant_id = NEW.variant_id AND location_id = NEW.location_id;
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER stock_reserved AFTER INSERT OR UPDATE OR DELETE ON stock_reservation
  FOR EACH ROW EXECUTE FUNCTION count_reservation();

-- ---------- Money ----------
CREATE TABLE payment (
  id                  uuid PRIMARY KEY,
  order_id            uuid NOT NULL REFERENCES sales_order ON DELETE CASCADE,
  module_id           text NOT NULL,                    -- 'core.cod', 'core.invoice'
  name                text NOT NULL,                    -- as the customer has seen it
  instructions        jsonb NOT NULL DEFAULT '{}',      -- what to do to pay, by languages, as it was then
  provider_ref        text,
  currency            currency_code NOT NULL REFERENCES currency,
  amount_minor        bigint NOT NULL CHECK (amount_minor > 0),
  -- The sums below are written only by the trigger of payment_transaction.
  authorized_minor    bigint NOT NULL DEFAULT 0 CHECK (authorized_minor >= 0),
  captured_minor      bigint NOT NULL DEFAULT 0 CHECK (captured_minor >= 0),
  refunded_minor      bigint NOT NULL DEFAULT 0 CHECK (refunded_minor >= 0),
  charged_back_minor  bigint NOT NULL DEFAULT 0,
  state               text NOT NULL DEFAULT 'created'
                      CHECK (state IN ('created','action_required','pending','authorized','captured','failed','cancelled')),
  version             int NOT NULL DEFAULT 1,
  created_at          timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX payment_provider_ref ON payment (module_id, provider_ref) WHERE provider_ref IS NOT NULL;
CREATE INDEX payment_order ON payment (order_id);

CREATE TABLE payment_transaction (                      -- the only source of sums
  id               uuid PRIMARY KEY,
  payment_id       uuid NOT NULL REFERENCES payment ON DELETE CASCADE,
  origin           text NOT NULL CHECK (origin IN ('core','provider')),  -- we have asked for it, or are told of it
  kind             text NOT NULL CHECK (kind IN ('authorize','capture','refund','void','chargeback','chargeback_reversal')),
  state            text NOT NULL CHECK (state IN ('pending','succeeded','failed')),
  amount_minor     bigint NOT NULL CHECK (amount_minor >= 0),
  provider_ref     text,
  idempotency_key  text UNIQUE,
  error            text,
  actor            text NOT NULL,
  occurred_at      timestamptz NOT NULL DEFAULT now(),
  CHECK (origin = 'provider' OR idempotency_key IS NOT NULL)
);
CREATE INDEX payment_transaction_payment ON payment_transaction (payment_id);
CREATE UNIQUE INDEX payment_transaction_ref ON payment_transaction (payment_id, kind, provider_ref) WHERE provider_ref IS NOT NULL;

-- We may not take or give back too much. What a provider tells is written down always: it is the truth, pleasant or not.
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
  IF NEW.origin = 'core' AND NEW.state <> 'failed' THEN
    IF NEW.kind = 'capture' AND s.capture_open > p.amount_minor THEN
      RAISE EXCEPTION 'capture exceeds payment amount' USING ERRCODE = 'check_violation', CONSTRAINT = 'payment_capture_limit';
    ELSIF NEW.kind = 'refund' AND s.refund_open > s.captured THEN
      RAISE EXCEPTION 'refund exceeds captured amount' USING ERRCODE = 'check_violation', CONSTRAINT = 'payment_refund_limit';
    END IF;
  END IF;
  UPDATE payment SET authorized_minor = s.authorized, captured_minor = s.captured, refunded_minor = s.refunded,
                     charged_back_minor = s.charged_back, version = version + 1
   WHERE id = NEW.payment_id;
  RETURN NULL;
END $$;
CREATE TRIGGER payment_apply AFTER INSERT OR UPDATE ON payment_transaction
  FOR EACH ROW EXECUTE FUNCTION apply_payment_transaction();

-- ---------- What has been sent ----------
CREATE TABLE shipment (
  id            uuid PRIMARY KEY,
  sub_order_id  uuid NOT NULL REFERENCES sub_order ON DELETE CASCADE,
  module_id     text,
  carrier       text NOT NULL DEFAULT '',
  tracking_no   text NOT NULL DEFAULT '',
  tracking_url  text NOT NULL DEFAULT '',
  state         text NOT NULL CHECK (state IN ('draft','label_created','in_transit','delivered','failed','returned','cancelled')),
  shipped_at    timestamptz,
  delivered_at  timestamptz,
  UNIQUE (sub_order_id, id)
);
CREATE TABLE shipment_line (
  shipment_id    uuid NOT NULL,
  sub_order_id   uuid NOT NULL,                         -- the keys do not let in a line of another vendor
  order_line_id  uuid NOT NULL,
  qty            quantity NOT NULL CHECK (qty > 0),
  PRIMARY KEY (shipment_id, order_line_id),
  FOREIGN KEY (sub_order_id, shipment_id)   REFERENCES shipment   (sub_order_id, id) ON DELETE CASCADE,
  FOREIGN KEY (sub_order_id, order_line_id) REFERENCES order_line (sub_order_id, id) ON DELETE CASCADE
);
CREATE INDEX shipment_line_line ON shipment_line (order_line_id);

-- Nobody sends more than has been ordered. The lock makes two who do it at once wait for each other.
CREATE FUNCTION check_shipped() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE l order_line; shipped numeric;
BEGIN
  SELECT * INTO l FROM order_line WHERE id = NEW.order_line_id FOR UPDATE;
  IF NOT FOUND THEN RETURN NULL; END IF;
  SELECT coalesce(sum(x.qty), 0) INTO shipped
    FROM shipment_line x JOIN shipment s ON s.id = x.shipment_id
   WHERE x.order_line_id = l.id AND s.state NOT IN ('cancelled','failed','returned');
  IF shipped > l.qty THEN
    RAISE EXCEPTION 'line % shipped more than ordered', l.id USING ERRCODE = 'check_violation', CONSTRAINT = 'shipped_too_much';
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER shipment_line_qty AFTER INSERT OR UPDATE ON shipment_line
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_shipped();
