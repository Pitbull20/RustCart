-- RustCart: решта каталогу. Основа вже стала міграцією 0003_catalog.sql, тут те, що приєднається пізніше.

CREATE TABLE brand_translation (
  brand_id          uuid NOT NULL REFERENCES brand ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  description_html  text NOT NULL DEFAULT '',
  meta_title        text NOT NULL DEFAULT '',
  meta_description  text NOT NULL DEFAULT '',
  PRIMARY KEY (brand_id, locale)
);

-- Що бачить покупець, коли товару немає: «Під замовлення», «2–3 дні», «Очікується».
CREATE TABLE availability_status (
  id           uuid PRIMARY KEY,
  code         text NOT NULL UNIQUE,
  label        jsonb NOT NULL,
  schema_org   text NOT NULL DEFAULT 'OutOfStock'       -- значення для мікророзмітки
               CHECK (schema_org IN ('OutOfStock','BackOrder','PreOrder','Discontinued','LimitedAvailability'))
);
ALTER TABLE product ADD COLUMN out_of_stock_status_id uuid REFERENCES availability_status;
ALTER TABLE product DROP CONSTRAINT product_kind_check,
  ADD CONSTRAINT product_kind_check CHECK (kind IN ('physical','digital','service','gift_card','bundle'));

-- Варіант, який уже продавали, не видаляється, а йде в архів.
ALTER TABLE variant DROP CONSTRAINT variant_status_check,
  ADD CONSTRAINT variant_status_check CHECK (status IN ('active','hidden','archived')),
  ADD COLUMN track_inventory boolean NOT NULL DEFAULT true;

-- Пошук вітрини: свій текст для кожної мови.
ALTER TABLE product_translation ADD COLUMN search_text text NOT NULL DEFAULT '',
  ADD COLUMN search tsvector GENERATED ALWAYS AS (to_tsvector('simple', search_text)) STORED;
CREATE INDEX product_translation_search ON product_translation USING gin (search);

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

-- ---------- Характеристики й зв'язки ----------
CREATE TABLE attribute_group (
  id uuid PRIMARY KEY, label jsonb NOT NULL, position int NOT NULL DEFAULT 0
);
ALTER TABLE attribute ADD COLUMN group_id uuid REFERENCES attribute_group;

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
