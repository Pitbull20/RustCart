-- Brands get pages of their own, products lead to each other and have tags.

-- ---------- Brands ----------
-- A name of a brand is not translated, and neither is its address. What is written about it is.
ALTER TABLE brand ADD COLUMN version int NOT NULL DEFAULT 1;
CREATE TABLE brand_translation (
  brand_id          uuid NOT NULL REFERENCES brand ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  description_html  text NOT NULL DEFAULT '',
  meta_title        text NOT NULL DEFAULT '',
  meta_description  text NOT NULL DEFAULT '',
  PRIMARY KEY (brand_id, locale)
);
-- Every store may sell things of any brand. Whether it does is known only when they are counted.
CREATE OR REPLACE VIEW page_store AS
  SELECT product_id AS entity_id, store_id FROM product_store
  UNION ALL SELECT category_id, store_id FROM category_store
  UNION ALL SELECT entry_id, store_id FROM content_store
  UNION ALL SELECT b.id, s.id FROM brand b CROSS JOIN store s;

-- ---------- Products ----------
CREATE TABLE product_relation (                         -- one way: a phone leads to its case, not the case to a phone
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  kind        text NOT NULL CHECK (kind IN ('related', 'accessory', 'upsell', 'cross_sell')),
  related_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  position    int NOT NULL,
  PRIMARY KEY (product_id, kind, related_id),
  CHECK (product_id <> related_id)
);
CREATE INDEX product_relation_related ON product_relation (related_id);
CREATE TABLE product_tag (
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  locale      locale_code NOT NULL,
  tag         text NOT NULL CHECK (tag <> ''),
  PRIMARY KEY (product_id, locale, tag)
);
