-- Money that somebody else takes for us: ways to pay that a module brings, what it has told, and what was asked of it.

-- ---------- A way to pay ----------
ALTER TABLE payment_method
  DROP CONSTRAINT payment_method_kind_check,
  ADD CONSTRAINT payment_method_kind_check CHECK (kind IN ('cod','invoice','module')),
  ADD COLUMN provider      text,                        -- a module, or 'core.trial'
  ADD COLUMN method        text NOT NULL DEFAULT '',    -- one of those that the module has in its manifest
  ADD COLUMN hold_minutes  int CHECK (hold_minutes BETWEEN 30 AND 1440),  -- how long goods wait for the money
  ADD CONSTRAINT payment_method_provider CHECK ((kind = 'module') = (provider IS NOT NULL));

-- ---------- The order ----------
-- Paid at once, and the money has not come yet: nobody writes letters about such an order and nobody packs it. Most people
-- who leave here never come back.
ALTER TABLE sales_order ADD COLUMN awaits_money boolean NOT NULL DEFAULT false;
-- Somebody has to decide what to do with the money. There are never many of them.
CREATE INDEX sales_order_money_left ON sales_order (placed_at DESC, id DESC)
  WHERE payment_status = 'overpaid' OR (state = 'cancelled' AND payment_status IN ('authorized','partially_paid','paid','partially_refunded'));

-- ---------- The payment ----------
ALTER TABLE payment
  ADD COLUMN method      text NOT NULL DEFAULT '',
  ADD COLUMN step        jsonb,                         -- where the customer goes to pay: rc_app::order::payment::Step
  ADD COLUMN test        boolean NOT NULL DEFAULT false,  -- no real money
  ADD COLUMN closed      boolean NOT NULL DEFAULT false,  -- the customer cannot pay it any more
  -- How much of the order this has paid. A part that has gone back is a discount, and nobody owes it again. If everything has
  -- gone back, it is as if nobody had paid here.
  ADD COLUMN counts_minor bigint NOT NULL GENERATED ALWAYS AS
    (CASE WHEN refunded_minor >= captured_minor - charged_back_minor THEN 0 ELSE captured_minor - charged_back_minor END) STORED,
  ADD COLUMN begun_at    timestamptz,                   -- when the provider was asked for the page
  ADD COLUMN expires_at  timestamptz,                   -- and not to take money later than this
  ADD COLUMN check_at    timestamptz,                   -- when to ask the provider what has become of it; NULL: never
  ADD COLUMN checks      int NOT NULL DEFAULT 0,        -- how many times it has been asked without an answer that ends it
  ADD COLUMN asked_at    timestamptz;                   -- the last time, whoever has asked
CREATE INDEX payment_check ON payment (check_at) WHERE check_at IS NOT NULL;

ALTER TABLE payment_transaction
  ADD COLUMN reason  text NOT NULL DEFAULT '',          -- why the money goes back; the customer sees it
  ADD COLUMN notify  boolean NOT NULL DEFAULT false,    -- and gets a letter when it has gone
  ADD COLUMN asked_at timestamptz,                      -- the provider may have heard of it since then
  ADD COLUMN said    boolean NOT NULL DEFAULT false;    -- it is done, says a person, and the provider has not confirmed it yet
-- Two stores have two accounts at the same provider, and each of them may count from one.
DROP INDEX payment_provider_ref;

-- As in 0012, with three differences. The limits are for what we ask, not for what is told about it later: the answer may
-- come after somebody has given the money back at the provider, and it is the truth all the same. Money that has been let
-- go is not held any more. What the bank has taken back cannot be given back once more.
CREATE OR REPLACE FUNCTION apply_payment_transaction() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE p payment; s record;
BEGIN
  IF TG_OP = 'UPDATE' AND OLD.state <> 'pending' AND NEW.state = 'pending' THEN
    RAISE EXCEPTION 'settled transaction cannot become pending again' USING ERRCODE = 'restrict_violation';
  END IF;
  SELECT * INTO p FROM payment WHERE id = NEW.payment_id FOR UPDATE;
  SELECT coalesce(sum(amount_minor) FILTER (WHERE kind = 'authorize' AND state = 'succeeded'), 0)
           - coalesce(sum(amount_minor) FILTER (WHERE kind = 'void' AND state = 'succeeded'), 0) AS authorized,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'capture'   AND state = 'succeeded'), 0) AS captured,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'capture'   AND state <> 'failed'),   0) AS capture_open,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'refund'    AND state = 'succeeded'), 0) AS refunded,
         coalesce(sum(amount_minor) FILTER (WHERE kind = 'refund'    AND state <> 'failed'),   0) AS refund_open,
         coalesce(sum(CASE kind WHEN 'chargeback' THEN amount_minor WHEN 'chargeback_reversal' THEN -amount_minor END)
                  FILTER (WHERE state = 'succeeded'), 0) AS charged_back
    INTO s FROM payment_transaction WHERE payment_id = NEW.payment_id;
  IF TG_OP = 'INSERT' AND NEW.origin = 'core' AND NEW.state <> 'failed' THEN
    IF NEW.kind = 'capture' AND s.capture_open > p.amount_minor THEN
      RAISE EXCEPTION 'capture exceeds payment amount' USING ERRCODE = 'check_violation', CONSTRAINT = 'payment_capture_limit';
    ELSIF NEW.kind = 'refund' AND s.refund_open + s.charged_back > s.captured THEN
      RAISE EXCEPTION 'refund exceeds captured amount' USING ERRCODE = 'check_violation', CONSTRAINT = 'payment_refund_limit';
    END IF;
  END IF;
  UPDATE payment SET authorized_minor = greatest(s.authorized, 0), captured_minor = s.captured, refunded_minor = s.refunded,
                     charged_back_minor = s.charged_back, version = version + 1
   WHERE id = NEW.payment_id;
  RETURN NULL;
END $$;

-- ---------- What providers tell ----------
-- First it is kept, then it is understood: a message that came while the module was switched off is not lost.
CREATE TABLE provider_event (
  id            uuid PRIMARY KEY,
  module_id     text NOT NULL,
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  headers       jsonb NOT NULL,                         -- [["stripe-signature", "…"]]
  query         text NOT NULL DEFAULT '',
  body          bytea NOT NULL CHECK (octet_length(body) <= 262144),
  state         text NOT NULL DEFAULT 'received' CHECK (state IN ('received','processed','rejected')),
  error         text,
  received_at   timestamptz NOT NULL DEFAULT now(),
  processed_at  timestamptz
);
CREATE INDEX provider_event_waiting ON provider_event (module_id, store_id) WHERE state = 'received';
CREATE INDEX provider_event_old ON provider_event (received_at);
