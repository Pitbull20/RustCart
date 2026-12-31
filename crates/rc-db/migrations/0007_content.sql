-- What the owner puts into the shop besides products: pages, menus, blocks on pages, own words on buttons.

-- ---------- Pages ----------
CREATE TABLE content_entry (
  id          uuid PRIMARY KEY,
  kind        text NOT NULL DEFAULT 'page' CHECK (kind IN ('page', 'article')),  -- articles come together with the blog
  status      text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published')),
  version     int NOT NULL DEFAULT 1,
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE content_translation (
  entry_id          uuid NOT NULL REFERENCES content_entry ON DELETE CASCADE,
  locale            locale_code NOT NULL,
  title             text NOT NULL CHECK (title <> ''),
  body_html         text NOT NULL DEFAULT '',
  meta_title        text NOT NULL DEFAULT '',
  meta_description  text NOT NULL DEFAULT '',
  PRIMARY KEY (entry_id, locale)
);
CREATE TABLE content_store (
  entry_id  uuid NOT NULL REFERENCES content_entry ON DELETE CASCADE,
  store_id  uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  PRIMARY KEY (entry_id, store_id)
);
CREATE INDEX content_store_store ON content_store (store_id);

-- Pages have addresses by the same rules as products and categories.
CREATE OR REPLACE VIEW page_store AS
  SELECT product_id AS entity_id, store_id FROM product_store
  UNION ALL SELECT category_id, store_id FROM category_store
  UNION ALL SELECT entry_id, store_id FROM content_store;

-- ---------- The look of a store ----------
-- Every process keeps menus, layouts and words of a store in memory. This number is read together with the store and
-- grows with every change of them, so nobody shows what is out of date, and no page asks for it twice.
ALTER TABLE store ADD COLUMN look_version bigint NOT NULL DEFAULT 1;

-- A menu is saved as a whole, and what it leads to is looked up when it is shown: a renamed category is renamed here
-- as well, and a hidden one disappears.
CREATE TABLE menu (
  store_id    uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  slot        text NOT NULL CHECK (slot ~ '^[a-z][a-z0-9_]{0,39}$'),             -- named by the theme: 'header', 'footer'
  items       jsonb NOT NULL,                           -- [{"label": {"uk": "…"}, "target": {"kind": "category", "id": "…"}, "children": […]}]
  version     int NOT NULL DEFAULT 1,
  PRIMARY KEY (store_id, slot)
);

-- Blocks of a kind of pages, or of one page of that kind.
CREATE TABLE page_layout (
  id          uuid PRIMARY KEY,
  store_id    uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  page_kind   text NOT NULL CHECK (page_kind IN ('home', 'category', 'product', 'page', 'search')),
  entity_id   uuid,                                     -- NULL: all pages of the kind that have none of their own
  draft       jsonb,                                    -- what is being prepared; NULL if it is the same as what is on show
  live        int,                                      -- the revision on show; NULL: as the theme has it
  version     int NOT NULL DEFAULT 1,
  UNIQUE NULLS NOT DISTINCT (store_id, page_kind, entity_id),
  CHECK (entity_id IS NULL OR page_kind IN ('category', 'product', 'page'))
);
CREATE INDEX page_layout_entity ON page_layout (entity_id) WHERE entity_id IS NOT NULL;
-- Everything that has ever been on show. Going back is choosing another row.
CREATE TABLE page_layout_revision (
  layout_id     uuid NOT NULL REFERENCES page_layout ON DELETE CASCADE,
  number        int NOT NULL,
  blocks        jsonb NOT NULL,                         -- {"main": [{"id": "…", "kind": "products", …}]}
  published_at  timestamptz NOT NULL,
  published_by  uuid REFERENCES staff_user ON DELETE SET NULL,
  PRIMARY KEY (layout_id, number)
);
ALTER TABLE page_layout ADD FOREIGN KEY (id, live) REFERENCES page_layout_revision (layout_id, number);
-- Pictures of the draft and of what is on show: a file that somebody sees cannot be deleted.
CREATE TABLE page_layout_media (
  layout_id  uuid NOT NULL REFERENCES page_layout ON DELETE CASCADE,
  media_id   uuid NOT NULL REFERENCES media,
  PRIMARY KEY (layout_id, media_id)
);
CREATE INDEX page_layout_media_media ON page_layout_media (media_id);

-- Own words instead of those of the theme. A language that the theme does not speak is translated the same way.
CREATE TABLE text_override (
  store_id  uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  locale    locale_code NOT NULL,
  key       text NOT NULL CHECK (key ~ '^[a-z][a-z0-9-]{0,99}$'),
  value     text NOT NULL CHECK (value <> ''),
  PRIMARY KEY (store_id, locale, key)
);
