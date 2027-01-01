-- What is in stock, promotions, the cart.

-- ---------- Stock ----------
-- Until the owner writes how many there are, a thing is sold without counting, as before.
ALTER TABLE variant ADD COLUMN track_stock boolean NOT NULL DEFAULT false;

CREATE TABLE stock_location (
  id         uuid PRIMARY KEY,
  vendor_id  uuid NOT NULL REFERENCES vendor,
  name       text NOT NULL CHECK (name <> ''),
  priority   int NOT NULL DEFAULT 0,                    -- the one with the highest goes first
  enabled    boolean NOT NULL DEFAULT true
);
CREATE INDEX stock_location_vendor ON stock_location (vendor_id);
-- The first one of a vendor has the same id, so that two people who begin to count at once do not make two.
INSERT INTO stock_location (id, vendor_id, name) SELECT id, id, 'Main' FROM vendor WHERE is_house;

CREATE TABLE stock_level (
  variant_id       uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  location_id      uuid NOT NULL REFERENCES stock_location,
  on_hand          quantity NOT NULL DEFAULT 0,
  reserved         quantity NOT NULL DEFAULT 0 CHECK (reserved >= 0),
  backorder_limit  quantity NOT NULL DEFAULT 0 CHECK (backorder_limit >= 0),  -- how many may be sold before they come
  PRIMARY KEY (variant_id, location_id)
);
CREATE INDEX stock_shortage ON stock_level (location_id) WHERE on_hand < reserved;

-- Only a new promise above what there is is refused. Counting, writing off and importing tell the truth even if it is
-- unpleasant: a shortage becomes a task for the owner.
CREATE FUNCTION guard_oversell() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE before quantity := 0;
BEGIN
  IF TG_OP = 'UPDATE' THEN before := OLD.reserved; END IF;
  IF NEW.reserved > before AND NEW.on_hand - NEW.reserved < -NEW.backorder_limit THEN
    RAISE EXCEPTION 'no_oversell: variant % at %', NEW.variant_id, NEW.location_id
      USING ERRCODE = 'check_violation', CONSTRAINT = 'no_oversell';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER no_oversell BEFORE INSERT OR UPDATE ON stock_level
  FOR EACH ROW EXECUTE FUNCTION guard_oversell();

CREATE TABLE stock_movement (                           -- why the number has changed, for ever
  id           uuid PRIMARY KEY,
  variant_id   uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  location_id  uuid NOT NULL REFERENCES stock_location,
  delta        quantity NOT NULL CHECK (delta <> 0),
  reason       text NOT NULL CHECK (reason IN ('sale','return','receipt','correction','transfer','import')),
  note         text NOT NULL DEFAULT '',
  ref_kind     text,
  ref_id       uuid,
  actor        text NOT NULL,                           -- 'staff:<id>', 'api:<id>', 'system'
  at           timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX stock_movement_variant ON stock_movement (variant_id, at DESC);

-- What can be ordered now. Nothing comes out if nobody counts it, and services and files never run out. A function and not
-- a view: a view with a sum would add up the whole stock for a page with one product.
CREATE FUNCTION variant_stock(variant uuid) RETURNS TABLE (available numeric, backorder numeric) LANGUAGE sql STABLE AS $$
  SELECT coalesce(sum(l.on_hand - l.reserved), 0), coalesce(sum(l.backorder_limit), 0)
  FROM variant v JOIN product p ON p.id = v.product_id AND p.kind = 'physical'
  LEFT JOIN (stock_level l JOIN stock_location s ON s.id = l.location_id AND s.enabled) ON l.variant_id = v.id
  WHERE v.id = $1 AND v.track_stock GROUP BY v.id
$$;

-- ---------- Promotions ----------
CREATE TABLE promotion (
  id                  uuid PRIMARY KEY,
  name                text NOT NULL CHECK (name <> ''), -- for the owner
  label               jsonb NOT NULL,                   -- for customers, by languages
  status              text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','active','archived')),
  requires_code       boolean NOT NULL DEFAULT false,
  conditions          jsonb NOT NULL DEFAULT '{}',      -- rc_domain::quote::promotion::Conditions
  effect              jsonb NOT NULL,                   -- rc_domain::quote::promotion::Effect
  priority            int NOT NULL DEFAULT 0,
  exclusive_group     text CHECK (exclusive_group <> ''),  -- of one group only the best works
  starts_at           timestamptz,
  ends_at             timestamptz CHECK (ends_at > starts_at),
  limit_total         int CHECK (limit_total > 0),
  limit_per_customer  int CHECK (limit_per_customer > 0),
  used_total          int NOT NULL DEFAULT 0 CHECK (used_total >= 0),
  version             int NOT NULL DEFAULT 1,
  created_at          timestamptz NOT NULL DEFAULT now(),
  CHECK (limit_total IS NULL OR used_total <= limit_total)
);
CREATE INDEX promotion_automatic ON promotion (id) WHERE status = 'active' AND NOT requires_code;
CREATE TABLE promotion_store (                          -- none: in every store
  promotion_id  uuid NOT NULL REFERENCES promotion ON DELETE CASCADE,
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  PRIMARY KEY (promotion_id, store_id)
);
CREATE TABLE promotion_code (
  id            uuid PRIMARY KEY,
  promotion_id  uuid NOT NULL REFERENCES promotion ON DELETE CASCADE,
  code          text NOT NULL CHECK (code <> ''),
  lookup        text NOT NULL,                          -- in capitals, written by the program: databases differ in what they think of ß
  main          boolean NOT NULL DEFAULT false,         -- the one in the form, others are made in bulk
  limit_total   int CHECK (limit_total > 0),
  used_total    int NOT NULL DEFAULT 0 CHECK (used_total >= 0),
  CHECK (limit_total IS NULL OR used_total <= limit_total)
);
CREATE UNIQUE INDEX promotion_code_value ON promotion_code (lookup);
CREATE UNIQUE INDEX promotion_code_main ON promotion_code (promotion_id) WHERE main;
CREATE INDEX promotion_code_promotion ON promotion_code (promotion_id, id);

-- ---------- The cart ----------
CREATE TABLE cart (
  id           uuid PRIMARY KEY,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  token_hash   bytea NOT NULL UNIQUE,                   -- not a session: whoever has it sees the cart and no account
  currency     currency_code NOT NULL REFERENCES currency,
  locale       locale_code NOT NULL,
  codes        text[] NOT NULL DEFAULT '{}',            -- as they have been typed
  version      int NOT NULL DEFAULT 1,
  created_at   timestamptz NOT NULL DEFAULT now(),
  updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX cart_old ON cart (updated_at);
CREATE TABLE cart_line (
  id           uuid PRIMARY KEY,                        -- in the order in which they were added
  cart_id      uuid NOT NULL REFERENCES cart ON DELETE CASCADE,
  variant_id   uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  qty          quantity NOT NULL CHECK (qty > 0),
  fingerprint  bytea NOT NULL,                          -- what makes it another line: the variant, and later engraving
  UNIQUE (cart_id, fingerprint)
);
CREATE INDEX cart_line_variant ON cart_line (variant_id);

-- How this store rounds. Countries want different things, and it cannot be changed for what has been sold.
ALTER TABLE store
  ADD COLUMN tax_rounding  text NOT NULL DEFAULT 'line' CHECK (tax_rounding IN ('line','document'));
