-- RustCart: що ще знадобиться кошику, замовленням, оплаті, поверненням і документам

-- Сам кошик уже в міграції 0011_cart.sql. Оформлення, доставка, замовлення, резерв, платежі й відвантаження — у 0012_orders.sql.
ALTER TABLE cart
  ADD COLUMN customer_id  uuid REFERENCES customer ON DELETE SET NULL,
  ADD COLUMN company_id   uuid REFERENCES company ON DELETE SET NULL;
ALTER TABLE cart_line
  ADD COLUMN modifiers             jsonb NOT NULL DEFAULT '[]',
  ADD COLUMN subscription_plan_id  uuid;
ALTER TABLE checkout
  ADD COLUMN tenders  jsonb NOT NULL DEFAULT '[]';      -- подарункові картки, кредит магазину

-- Доставка, яку рахує модуль.
ALTER TABLE shipping_method
  DROP CONSTRAINT shipping_method_kind_check,
  ADD CHECK (kind IN ('address','branch','pickup','module')),
  ADD COLUMN module_id  text,
  ADD CHECK ((kind = 'module') = (module_id IS NOT NULL));
ALTER TABLE payment_method
  DROP CONSTRAINT payment_method_kind_check,
  ADD CHECK (kind IN ('cod','invoice','module')),
  ADD COLUMN module_id  text,
  ADD CHECK ((kind = 'module') = (module_id IS NOT NULL));

-- ---------- Замовлення ----------
CREATE TABLE order_status (                             -- власні статуси власника
  id        uuid PRIMARY KEY,
  code      text NOT NULL UNIQUE,
  label     jsonb NOT NULL,
  color     text NOT NULL DEFAULT '#888888',
  notify    boolean NOT NULL DEFAULT false,
  position  int NOT NULL DEFAULT 0
);
ALTER TABLE sales_order
  ADD COLUMN customer_id         uuid REFERENCES customer ON DELETE SET NULL,
  ADD COLUMN company_id          uuid REFERENCES company,
  ADD COLUMN purchase_order_no   text,
  ADD COLUMN base_currency_rate  numeric(24,12) NOT NULL DEFAULT 1 CHECK (base_currency_rate > 0),
  ADD COLUMN status_id           uuid REFERENCES order_status,
  ADD COLUMN tax_evidence        jsonb NOT NULL DEFAULT '[]',   -- докази місця покупця для цифрових товарів
  ADD COLUMN tax_exemption       jsonb,                         -- податковий номер, дата перевірки, підстава нульової ставки
  ADD COLUMN pricing_trace       jsonb NOT NULL DEFAULT '{}',   -- пояснення кожної копійки
  ADD COLUMN revision            int NOT NULL DEFAULT 1;        -- зростає з кожним редагуванням складу замовлення
CREATE INDEX sales_order_customer ON sales_order (customer_id, placed_at DESC);
ALTER TABLE order_line
  ADD COLUMN cancelled_qty  quantity NOT NULL DEFAULT 0,        -- скільки скасовано; суми рядка вже без них
  ADD CHECK (cancelled_qty BETWEEN 0 AND qty);

-- ---------- Оплата ----------
ALTER TABLE payment
  ADD COLUMN purpose  text NOT NULL DEFAULT 'order' CHECK (purpose IN ('order','setup')),  -- setup: лише зберегти картку
  DROP CONSTRAINT payment_amount_minor_check,
  ADD CONSTRAINT payment_amount CHECK (amount_minor > 0 OR (purpose = 'setup' AND amount_minor = 0));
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

ALTER TABLE payment_transaction ADD COLUMN refund_id uuid REFERENCES refund;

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
ALTER TABLE shipment
  ADD COLUMN location_id     uuid REFERENCES stock_location,
  ADD COLUMN label_media_id  uuid REFERENCES media;
CREATE INDEX shipment_active ON shipment (module_id, state) WHERE state IN ('label_created','in_transit');
ALTER TABLE shipment_line
  ADD COLUMN refused_qty  quantity NOT NULL DEFAULT 0,          -- покупець не забрав частину посилки
  ADD CHECK (refused_qty BETWEEN 0 AND qty);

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
DROP TRIGGER shipment_line_qty ON shipment_line;
DROP FUNCTION check_shipped;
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
-- Лічильники вже є: number_series, код на кшталт 'store-ua:invoice:2027'.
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
