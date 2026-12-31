-- Catalogue: categories, brands, options, attributes, products and their base prices.

-- ---------- Languages of names ----------
-- Short labels are jsonb, {"uk": "Колір", "en": "Colour"}. Texts of products and categories have tables of
-- their own: they are searched and have addresses.

CREATE TABLE tax_class (
  id    uuid PRIMARY KEY,
  code  text NOT NULL UNIQUE,
  name  text NOT NULL
);
INSERT INTO tax_class VALUES (gen_random_uuid(), 'standard', 'Standard');

CREATE TABLE brand (
  id          uuid PRIMARY KEY,
  name        text NOT NULL CHECK (name <> ''),
  media_id    uuid REFERENCES media,
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX brand_name ON brand (lower(name));

-- ---------- Categories ----------
CREATE TABLE category (
  id          uuid PRIMARY KEY,
  parent_id   uuid REFERENCES category,
  path        uuid[] NOT NULL,                          -- from the root to itself
  status      text NOT NULL DEFAULT 'active' CHECK (status IN ('active','hidden')),
  media_id    uuid REFERENCES media,
  position    int NOT NULL DEFAULT 0,
  created_at  timestamptz NOT NULL DEFAULT now(),
  version     int NOT NULL DEFAULT 1,
  CHECK (path[cardinality(path)] = id),
  CHECK (parent_id IS NOT DISTINCT FROM path[cardinality(path) - 1]),
  CONSTRAINT category_depth CHECK (cardinality(path) <= 10)
);
CREATE INDEX category_parent ON category (parent_id, position);
CREATE INDEX category_path   ON category USING gin (path);
CREATE TABLE category_translation (
  category_id       uuid NOT NULL REFERENCES category ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  name              text NOT NULL CHECK (name <> ''),
  description_html  text NOT NULL DEFAULT '',
  meta_title        text NOT NULL DEFAULT '',
  meta_description  text NOT NULL DEFAULT '',
  PRIMARY KEY (category_id, locale)
);
CREATE TABLE category_store (
  category_id  uuid NOT NULL REFERENCES category ON DELETE CASCADE,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  PRIMARY KEY (category_id, store_id)
);
CREATE INDEX category_store_store ON category_store (store_id);

-- ---------- Products ----------
CREATE TABLE product (
  id            uuid PRIMARY KEY,
  vendor_id     uuid NOT NULL REFERENCES vendor,
  kind          text NOT NULL DEFAULT 'physical' CHECK (kind IN ('physical','digital','service')),
  status        text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','active','archived')),
  brand_id      uuid REFERENCES brand,
  tax_class_id  uuid NOT NULL REFERENCES tax_class,
  min_qty       quantity NOT NULL DEFAULT 1 CHECK (min_qty > 0),
  qty_step      quantity NOT NULL DEFAULT 1 CHECK (qty_step > 0),
  max_qty       quantity,
  -- For the list in the admin UI, which has to be quick with any number of languages. Written by the
  -- application together with whatever they are made of, see catalog::product::refresh.
  title         text NOT NULL DEFAULT '',               -- the name in the main language, or in any
  search_text   text NOT NULL DEFAULT '',               -- names in all languages, SKUs, codes, the brand
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  version       int NOT NULL DEFAULT 1,                 -- two people do not overwrite each other
  CHECK (max_qty IS NULL OR max_qty >= min_qty)
);
CREATE INDEX product_status ON product (status, id);
CREATE INDEX product_brand  ON product (brand_id, id);
CREATE INDEX product_vendor ON product (vendor_id, id);
CREATE INDEX product_updated ON product (updated_at DESC, id DESC);
CREATE INDEX product_title  ON product (title COLLATE "und-x-icu", id);
CREATE INDEX product_search ON product USING gin (search_text gin_trgm_ops);

CREATE TABLE product_translation (
  product_id        uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  name              text NOT NULL CHECK (name <> ''),
  summary           text NOT NULL DEFAULT '',
  description_html  text NOT NULL DEFAULT '',
  meta_title        text NOT NULL DEFAULT '',
  meta_description  text NOT NULL DEFAULT '',
  PRIMARY KEY (product_id, locale)
);

-- In which stores it is sold, and since when.
CREATE TABLE product_store (
  store_id         uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  product_id       uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  available_from   timestamptz NOT NULL DEFAULT now(),
  available_until  timestamptz,
  PRIMARY KEY (store_id, product_id),
  CHECK (available_until > available_from)
);
CREATE INDEX product_store_product ON product_store (product_id);

CREATE TABLE product_category (
  product_id   uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  category_id  uuid NOT NULL REFERENCES category ON DELETE CASCADE,
  is_primary   boolean NOT NULL DEFAULT false,          -- for breadcrumbs and the canonical address
  position     int NOT NULL DEFAULT 0,
  PRIMARY KEY (product_id, category_id)
);
CREATE UNIQUE INDEX product_primary_category ON product_category (product_id) WHERE is_primary;
CREATE INDEX product_category_list ON product_category (category_id, position, product_id);

-- ---------- Options: what variants differ in ----------
CREATE TABLE option_type (
  id          uuid PRIMARY KEY,
  code        text NOT NULL UNIQUE,                     -- 'color'
  label       jsonb NOT NULL,
  display     text NOT NULL DEFAULT 'buttons' CHECK (display IN ('buttons','select','swatch','image')),
  version     int NOT NULL DEFAULT 1
);
CREATE TABLE option_value (
  id              uuid PRIMARY KEY,
  option_type_id  uuid NOT NULL REFERENCES option_type ON DELETE CASCADE,
  code            text NOT NULL,
  label           jsonb NOT NULL,
  swatch          text CHECK (swatch ~ '^#[0-9a-f]{6}$'),
  media_id        uuid REFERENCES media,
  position        int NOT NULL DEFAULT 0,
  UNIQUE (option_type_id, code),
  UNIQUE (option_type_id, id)
);
CREATE TABLE product_option (
  product_id      uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  option_type_id  uuid NOT NULL REFERENCES option_type,
  position        int NOT NULL DEFAULT 0,
  PRIMARY KEY (product_id, option_type_id)
);
CREATE INDEX product_option_type ON product_option (option_type_id);

-- What is sold and counted. A simple product has exactly one.
CREATE TABLE variant (
  id                 uuid PRIMARY KEY,
  product_id         uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  sku                text NOT NULL CHECK (sku <> ''),
  option_signature   text NOT NULL DEFAULT '',          -- sorted ids of values; '' for a simple product
  status             text NOT NULL DEFAULT 'active' CHECK (status IN ('active','hidden')),
  weight_g           numeric(14,3) CHECK (weight_g >= 0),
  length_mm          numeric(12,2) CHECK (length_mm >= 0),
  width_mm           numeric(12,2) CHECK (width_mm >= 0),
  height_mm          numeric(12,2) CHECK (height_mm >= 0),
  position           int NOT NULL DEFAULT 0,
  UNIQUE (product_id, option_signature) DEFERRABLE INITIALLY DEFERRED,
  UNIQUE (product_id, id)
);
CREATE UNIQUE INDEX variant_sku ON variant (lower(sku));
-- For products whose author does not care about article numbers.
CREATE SEQUENCE sku_number START 100001;

CREATE TABLE variant_option_value (
  product_id       uuid NOT NULL,
  variant_id       uuid NOT NULL,
  option_type_id   uuid NOT NULL,
  option_value_id  uuid NOT NULL,
  PRIMARY KEY (variant_id, option_type_id),
  FOREIGN KEY (product_id, variant_id)          REFERENCES variant (product_id, id) ON DELETE CASCADE,
  FOREIGN KEY (product_id, option_type_id)      REFERENCES product_option (product_id, option_type_id),
  FOREIGN KEY (option_type_id, option_value_id) REFERENCES option_value (option_type_id, id)
);
CREATE INDEX variant_option_value_value   ON variant_option_value (option_value_id);
CREATE INDEX variant_option_value_product ON variant_option_value (product_id, option_type_id);

CREATE TABLE variant_code (
  variant_id  uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  kind        text NOT NULL CHECK (kind ~ '^[a-z0-9_]{1,20}$'),  -- ean, upc, jan, isbn, mpn, gtin or your own
  value       text NOT NULL CHECK (value <> ''),
  PRIMARY KEY (variant_id, kind)
);
CREATE INDEX variant_code_value ON variant_code (value);

-- ---------- Pictures ----------
-- A picture without a variant is common for all of them.
CREATE TABLE product_media (
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  media_id    uuid NOT NULL REFERENCES media,
  position    int NOT NULL DEFAULT 0,
  PRIMARY KEY (product_id, media_id)
);
CREATE INDEX product_media_media ON product_media (media_id);
CREATE TABLE variant_media (
  product_id  uuid NOT NULL,
  variant_id  uuid NOT NULL,
  media_id    uuid NOT NULL,
  PRIMARY KEY (variant_id, media_id),
  FOREIGN KEY (product_id, variant_id) REFERENCES variant (product_id, id) ON DELETE CASCADE,
  FOREIGN KEY (product_id, media_id)   REFERENCES product_media (product_id, media_id) ON DELETE CASCADE
);
CREATE INDEX variant_media_product ON variant_media (product_id, media_id);

-- ---------- Attributes ----------
CREATE TABLE attribute (
  id          uuid PRIMARY KEY,
  code        text NOT NULL UNIQUE,
  kind        text NOT NULL CHECK (kind IN ('text','number','bool','date','enum')),
  unit        text NOT NULL DEFAULT '',
  label       jsonb NOT NULL,
  filterable  boolean NOT NULL DEFAULT false,
  comparable  boolean NOT NULL DEFAULT true,
  position    int NOT NULL DEFAULT 0,
  version     int NOT NULL DEFAULT 1
);
CREATE TABLE attribute_choice (
  id            uuid PRIMARY KEY,
  attribute_id  uuid NOT NULL REFERENCES attribute ON DELETE CASCADE,
  code          text NOT NULL,
  label         jsonb NOT NULL,
  position      int NOT NULL DEFAULT 0,
  UNIQUE (attribute_id, code),
  UNIQUE (attribute_id, id)
);
CREATE TABLE product_attribute (
  product_id    uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  attribute_id  uuid NOT NULL REFERENCES attribute,
  locale        locale_code,                            -- for texts only
  value_text    text,
  value_number  numeric(20,6),
  value_bool    boolean,
  value_date    date,
  choice_id     uuid,
  CHECK (num_nonnulls(value_text, value_number, value_bool, value_date, choice_id) = 1),
  CHECK ((value_text IS NULL) = (locale IS NULL)),
  UNIQUE NULLS NOT DISTINCT (product_id, attribute_id, locale, choice_id),
  FOREIGN KEY (attribute_id, choice_id) REFERENCES attribute_choice (attribute_id, id)
);
CREATE INDEX product_attribute_choice ON product_attribute (choice_id, product_id) WHERE choice_id IS NOT NULL;
CREATE INDEX product_attribute_number ON product_attribute (attribute_id, value_number) WHERE value_number IS NOT NULL;

-- ---------- Prices ----------
CREATE TABLE price_list (
  id                  uuid PRIMARY KEY,
  code                text NOT NULL UNIQUE,
  name                text NOT NULL,
  kind                text NOT NULL CHECK (kind IN ('base','sale','group','contract')),
  currency            currency_code NOT NULL REFERENCES currency,
  prices_include_tax  boolean NOT NULL DEFAULT true,
  priority            int NOT NULL DEFAULT 0
);
-- The price written in the product itself. Appears together with the first store that sells in this currency.
CREATE UNIQUE INDEX price_list_base ON price_list (currency) WHERE kind = 'base';
CREATE TABLE price (
  price_list_id  uuid NOT NULL REFERENCES price_list ON DELETE CASCADE,
  variant_id     uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  min_qty        quantity NOT NULL DEFAULT 1 CHECK (min_qty > 0),
  amount         unit_amount NOT NULL CHECK (amount >= 0),
  compare_at     unit_amount CHECK (compare_at > amount),
  PRIMARY KEY (variant_id, price_list_id, min_qty)
);
-- For "the lowest price in 30 days", which the EU demands next to a discount. It cannot be restored
-- afterwards, so it is kept from the first day.
CREATE TABLE price_history (
  variant_id      uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  price_list_id   uuid NOT NULL REFERENCES price_list ON DELETE CASCADE,
  min_qty         quantity NOT NULL,
  amount          unit_amount,                          -- NULL: the price was removed
  effective_from  timestamptz NOT NULL,
  PRIMARY KEY (variant_id, price_list_id, min_qty, effective_from)
);
INSERT INTO price_list (id, code, name, kind, currency)
  SELECT gen_random_uuid(), 'base-' || lower(currency), 'Base ' || currency, 'base', currency FROM store_currency GROUP BY currency;

-- ---------- Work with many products at once ----------
CREATE TABLE import_run (
  id           uuid PRIMARY KEY,
  file_name    text NOT NULL,
  state        text NOT NULL DEFAULT 'ready' CHECK (state IN ('ready','running','done','cancelled')),
  columns      jsonb NOT NULL,                          -- header as it is understood
  total        int NOT NULL,                            -- rows
  position     int NOT NULL DEFAULT 0,                  -- the last processed row
  processed    int NOT NULL DEFAULT 0,                  -- rows gone through
  failed       int NOT NULL DEFAULT 0,                  -- rows with errors
  created      int NOT NULL DEFAULT 0,                  -- products
  updated      int NOT NULL DEFAULT 0,
  unchanged    int NOT NULL DEFAULT 0,
  created_by   uuid REFERENCES staff_user,
  created_at   timestamptz NOT NULL DEFAULT now(),
  finished_at  timestamptz
);
-- Two imports at once would fight for the same products.
CREATE UNIQUE INDEX import_run_running ON import_run ((true)) WHERE state = 'running';
CREATE TABLE import_row (
  run_id  uuid NOT NULL REFERENCES import_run ON DELETE CASCADE,
  line    int NOT NULL,                                 -- as a spreadsheet numbers them
  item    text NOT NULL,                                -- equal for rows that make one product
  data    jsonb NOT NULL,
  error   jsonb,
  -- What the row has become a part of: rows of one product may be far from each other.
  product_id  uuid,
  PRIMARY KEY (run_id, line)
);
CREATE INDEX import_row_error ON import_row (run_id, line) WHERE error IS NOT NULL;
CREATE INDEX import_row_item  ON import_row (run_id, item);
