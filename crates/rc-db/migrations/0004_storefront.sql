-- What the storefront needs: addresses of pages and taxes for showing prices.

-- ---------- Addresses ----------
-- The first draft of this table was never written to. It allowed one address to mean different things in
-- different languages, so a link to a page that is not translated yet could open something else.
DROP TABLE url_route;

-- Every address of a store belongs to one thing, forever or until the owner gives it to another one.
CREATE TABLE url_path (
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  path         text NOT NULL CHECK (path = lower(path) AND path !~ '(^/|/$|//)' AND length(path) BETWEEN 1 AND 255),
  entity_kind  text NOT NULL,                           -- 'product', 'category'
  entity_id    uuid NOT NULL,
  PRIMARY KEY (store_id, path),
  UNIQUE (entity_id, store_id, path)
);
-- The one in use now, for each language that has a text. All others lead to it.
CREATE TABLE url_canonical (
  entity_id  uuid NOT NULL,
  store_id   uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  locale     locale_code NOT NULL,
  path       text NOT NULL,
  PRIMARY KEY (entity_id, store_id, locale),
  -- Not a cascade: an address that has just come into use must not disappear together with the old one.
  CONSTRAINT url_canonical_path FOREIGN KEY (entity_id, store_id, path) REFERENCES url_path (entity_id, store_id, path)
);

-- Where a page is now. It leaves a store together with its address, and then the address is free.
CREATE VIEW page_store AS
  SELECT product_id AS entity_id, store_id FROM product_store UNION ALL SELECT category_id, store_id FROM category_store;

-- ---------- What a visitor may see ----------
-- A category is on show only together with everything above it.
CREATE VIEW category_on_show AS
  SELECT s.store_id, c.id, c.parent_id, c.path, c.position, c.media_id
  FROM category c JOIN category_store s ON s.category_id = c.id
  WHERE NOT EXISTS (
    SELECT FROM category a WHERE a.id = ANY (c.path) AND (a.status <> 'active'
      OR NOT EXISTS (SELECT FROM category_store x WHERE x.category_id = a.id AND x.store_id = s.store_id)));

-- What the lists of the storefront are made of. A big category holds tens of thousands of products, and they have to
-- be counted and sorted in a moment, so everything needed for it is already together. Both tables are written by the
-- application whenever a product changes, see catalog::product::refresh.
CREATE TABLE category_listing (                         -- products that are on sale, by their own categories
  store_id         uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  category_id      uuid NOT NULL REFERENCES category ON DELETE CASCADE,
  product_id       uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  position         int NOT NULL,
  available_from   timestamptz NOT NULL,
  available_until  timestamptz,
  PRIMARY KEY (store_id, category_id, product_id) INCLUDE (position, available_from, available_until)
);
CREATE INDEX category_listing_product ON category_listing (product_id);
CREATE INDEX category_listing_category ON category_listing (category_id);
CREATE TABLE product_price (                            -- of variants that are not hidden
  price_list_id  uuid NOT NULL REFERENCES price_list ON DELETE CASCADE,
  product_id     uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  min            unit_amount NOT NULL,
  max            unit_amount NOT NULL,
  compare_at     unit_amount,                           -- of the cheapest one
  tax_class_id   uuid NOT NULL REFERENCES tax_class,    -- of the product: prices are compared together with the tax
  PRIMARY KEY (price_list_id, product_id) INCLUDE (min, tax_class_id)
);
CREATE INDEX product_price_product ON product_price (product_id);
-- ---------- Taxes ----------
ALTER TABLE store
  ADD COLUMN country               country_code REFERENCES country,   -- whose taxes are in the prices shown to a stranger
  ADD COLUMN show_prices_with_tax  boolean NOT NULL DEFAULT true;

CREATE TABLE tax_rate (
  id       uuid PRIMARY KEY,
  zone_id  uuid NOT NULL REFERENCES zone,
  name     text NOT NULL CHECK (name <> ''),            -- as it is written in a receipt: "VAT 20%"
  percent  numeric(9,6) NOT NULL CHECK (percent >= 0)
);
CREATE INDEX tax_rate_zone ON tax_rate (zone_id);
CREATE TABLE tax_rule (
  tax_class_id  uuid NOT NULL REFERENCES tax_class ON DELETE CASCADE,
  tax_rate_id   uuid NOT NULL REFERENCES tax_rate ON DELETE CASCADE,
  PRIMARY KEY (tax_rate_id, tax_class_id)
);
CREATE INDEX tax_rule_class ON tax_rule (tax_class_id);
CREATE INDEX zone_rule_country ON zone_rule (country, zone_id);
