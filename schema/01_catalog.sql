-- RustCart: каталог

CREATE TABLE tax_class (id uuid PRIMARY KEY, code text NOT NULL UNIQUE, name text NOT NULL);

CREATE TABLE brand (
  id        uuid PRIMARY KEY,
  name      text NOT NULL,
  media_id  uuid REFERENCES media,
  position  int NOT NULL DEFAULT 0
);
CREATE TABLE brand_translation (
  brand_id          uuid NOT NULL REFERENCES brand ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  description_html  text NOT NULL DEFAULT '',
  meta_title        text,
  meta_description  text,
  PRIMARY KEY (brand_id, locale)
);

CREATE TABLE category (
  id         uuid PRIMARY KEY,
  parent_id  uuid REFERENCES category,
  path       uuid[] NOT NULL,                           -- від кореня до себе включно
  status     text NOT NULL DEFAULT 'active' CHECK (status IN ('active','hidden')),
  media_id   uuid REFERENCES media,
  position   int NOT NULL DEFAULT 0,
  CHECK (path[cardinality(path)] = id),
  CHECK (parent_id IS DISTINCT FROM id)
);
CREATE INDEX category_parent ON category (parent_id, position);
CREATE INDEX category_path   ON category USING gin (path);
CREATE TABLE category_translation (
  category_id       uuid NOT NULL REFERENCES category ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  name              text NOT NULL,
  description_html  text NOT NULL DEFAULT '',
  meta_title        text,
  meta_description  text,
  PRIMARY KEY (category_id, locale)
);
CREATE TABLE category_store (
  category_id  uuid NOT NULL REFERENCES category ON DELETE CASCADE,
  store_id     uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  PRIMARY KEY (category_id, store_id)
);

-- Що бачить покупець, коли товару немає: «Під замовлення», «2–3 дні», «Очікується».
CREATE TABLE availability_status (
  id           uuid PRIMARY KEY,
  code         text NOT NULL UNIQUE,
  label        jsonb NOT NULL,
  schema_org   text NOT NULL DEFAULT 'OutOfStock'       -- значення для мікророзмітки
               CHECK (schema_org IN ('OutOfStock','BackOrder','PreOrder','Discontinued','LimitedAvailability'))
);

CREATE TABLE product (
  id            uuid PRIMARY KEY,
  vendor_id     uuid NOT NULL REFERENCES vendor,
  kind          text NOT NULL DEFAULT 'physical'
                CHECK (kind IN ('physical','digital','service','gift_card','bundle')),
  status        text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','active','archived')),
  brand_id      uuid REFERENCES brand,
  tax_class_id  uuid NOT NULL REFERENCES tax_class,
  min_qty       quantity NOT NULL DEFAULT 1 CHECK (min_qty > 0),
  qty_step      quantity NOT NULL DEFAULT 1 CHECK (qty_step > 0),
  max_qty       quantity,
  out_of_stock_status_id uuid REFERENCES availability_status,
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  version       int NOT NULL DEFAULT 1,                 -- оптимістичне блокування в адмінці
  CHECK (max_qty IS NULL OR max_qty >= min_qty)
);
CREATE INDEX product_vendor ON product (vendor_id, status);
CREATE INDEX product_brand  ON product (brand_id) WHERE status = 'active';

CREATE TABLE product_translation (
  product_id        uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  name              text NOT NULL,
  summary           text NOT NULL DEFAULT '',
  description_html  text NOT NULL DEFAULT '',
  meta_title        text,
  meta_description  text,
  search_text       text NOT NULL DEFAULT '',           -- назва, SKU, коди, бренд, атрибути; пише застосунок
  search            tsvector GENERATED ALWAYS AS (to_tsvector('simple', search_text)) STORED,
  PRIMARY KEY (product_id, locale)
);
CREATE INDEX product_search ON product_translation USING gin (search);
CREATE INDEX product_trgm   ON product_translation USING gin (search_text gin_trgm_ops);

-- Публікація товару в конкретному магазині.
CREATE TABLE product_store (
  store_id      uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  product_id    uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  available_from   timestamptz NOT NULL DEFAULT now(),
  available_until  timestamptz,
  position      int NOT NULL DEFAULT 0,
  PRIMARY KEY (store_id, product_id)
);
CREATE INDEX product_store_product ON product_store (product_id);

-- ---------- Опції, що утворюють варіанти ----------
CREATE TABLE option_type (
  id     uuid PRIMARY KEY,
  code   text NOT NULL UNIQUE,                          -- 'color'
  label  jsonb NOT NULL,
  display text NOT NULL DEFAULT 'buttons' CHECK (display IN ('buttons','select','swatch','image'))
);
CREATE TABLE option_value (
  id              uuid PRIMARY KEY,
  option_type_id  uuid NOT NULL REFERENCES option_type ON DELETE CASCADE,
  code            text NOT NULL,
  label           jsonb NOT NULL,
  swatch          text,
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

-- Варіант = одиниця продажу (SKU). У простого товару він рівно один.
CREATE TABLE variant (
  id                 uuid PRIMARY KEY,
  product_id         uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  sku                text NOT NULL,
  option_signature   text NOT NULL DEFAULT '',          -- відсортовані id значень; '' для простого товару
  status             text NOT NULL DEFAULT 'active' CHECK (status IN ('active','hidden','archived')),
  requires_shipping  boolean NOT NULL DEFAULT true,
  track_inventory    boolean NOT NULL DEFAULT true,
  weight_g           numeric(14,3) CHECK (weight_g >= 0),
  length_mm          numeric(12,2),
  width_mm           numeric(12,2),
  height_mm          numeric(12,2),
  position           int NOT NULL DEFAULT 0,
  UNIQUE (product_id, option_signature),
  UNIQUE (product_id, id)
);
CREATE UNIQUE INDEX variant_sku ON variant (lower(sku));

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

CREATE TABLE variant_code (
  variant_id  uuid NOT NULL REFERENCES variant ON DELETE CASCADE,
  kind        text NOT NULL,                            -- ean, upc, jan, isbn, mpn, gtin, власні
  value       text NOT NULL,
  PRIMARY KEY (variant_id, kind)
);
CREATE INDEX variant_code_value ON variant_code (value);

-- ---------- Модифікатори: доповнюють позицію, але варіанта не утворюють ----------
CREATE TABLE modifier (
  id          uuid PRIMARY KEY,
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  kind        text NOT NULL CHECK (kind IN ('text','textarea','select','checkbox','file','date','time','datetime')),
  label       jsonb NOT NULL,
  required    boolean NOT NULL DEFAULT false,
  rules       jsonb NOT NULL DEFAULT '{}',              -- довжина, типи файлів, мін./макс. вибір
  position    int NOT NULL DEFAULT 0
);
CREATE TABLE modifier_value (
  id             uuid PRIMARY KEY,
  modifier_id    uuid NOT NULL REFERENCES modifier ON DELETE CASCADE,
  label          jsonb NOT NULL,
  weight_delta_g numeric(14,3) NOT NULL DEFAULT 0,
  position       int NOT NULL DEFAULT 0
);

-- ---------- Характеристики ----------
CREATE TABLE attribute_group (
  id uuid PRIMARY KEY, label jsonb NOT NULL, position int NOT NULL DEFAULT 0
);
CREATE TABLE attribute (
  id          uuid PRIMARY KEY,
  group_id    uuid REFERENCES attribute_group,
  code        text NOT NULL UNIQUE,
  kind        text NOT NULL CHECK (kind IN ('text','number','bool','date','enum')),
  unit        text,
  label       jsonb NOT NULL,
  filterable  boolean NOT NULL DEFAULT false,
  comparable  boolean NOT NULL DEFAULT true,
  position    int NOT NULL DEFAULT 0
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
  id            uuid PRIMARY KEY,
  product_id    uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  attribute_id  uuid NOT NULL REFERENCES attribute,
  locale        locale_code,                            -- лише для текстових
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

-- ---------- Зв'язки ----------
CREATE TABLE product_category (
  product_id   uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  category_id  uuid NOT NULL REFERENCES category ON DELETE CASCADE,
  is_primary   boolean NOT NULL DEFAULT false,          -- для хлібних крихт і канонічного шляху
  position     int NOT NULL DEFAULT 0,
  PRIMARY KEY (product_id, category_id)
);
CREATE UNIQUE INDEX product_primary_category ON product_category (product_id) WHERE is_primary;
CREATE INDEX product_category_list ON product_category (category_id, position, product_id);

CREATE TABLE product_media (
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  media_id    uuid NOT NULL REFERENCES media,
  variant_id  uuid REFERENCES variant ON DELETE CASCADE,
  position    int NOT NULL DEFAULT 0,
  UNIQUE NULLS NOT DISTINCT (product_id, media_id, variant_id)
);

CREATE TABLE product_relation (
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  related_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  kind        text NOT NULL CHECK (kind IN ('related','upsell','cross_sell','accessory')),
  position    int NOT NULL DEFAULT 0,
  PRIMARY KEY (product_id, kind, related_id),
  CHECK (product_id <> related_id)
);

CREATE TABLE product_tag (
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  locale      locale_code NOT NULL,
  tag         text NOT NULL,
  PRIMARY KEY (product_id, locale, tag)
);
CREATE INDEX product_tag_lookup ON product_tag (locale, tag);

CREATE TABLE bundle_item (
  bundle_id   uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  variant_id  uuid NOT NULL REFERENCES variant,
  qty         quantity NOT NULL CHECK (qty > 0),
  PRIMARY KEY (bundle_id, variant_id)
);
