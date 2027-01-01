-- Which theme a store wears, how its owner has tuned it, and files of themes changed in the admin panel.
-- Themes themselves are folders on the disk, so there is no table of them. `store.theme_id` of the first draft was
-- never used.
ALTER TABLE store ADD COLUMN theme text NOT NULL DEFAULT 'default' CHECK (theme ~ '^[a-z][a-z0-9-]{0,39}$');

-- Values of the form that `theme.toml` describes. They wait here while the store wears another theme.
CREATE TABLE theme_setting (
  store_id  uuid NOT NULL REFERENCES store ON DELETE CASCADE,
  theme     text NOT NULL,
  values    jsonb NOT NULL CHECK (jsonb_typeof(values) = 'object'),
  version   int NOT NULL DEFAULT 1,
  PRIMARY KEY (store_id, theme)
);
CREATE TABLE theme_setting_media (                      -- a logo that somebody sees cannot be deleted
  store_id  uuid NOT NULL,
  theme     text NOT NULL,
  media_id  uuid NOT NULL REFERENCES media,
  PRIMARY KEY (store_id, theme, media_id),
  FOREIGN KEY (store_id, theme) REFERENCES theme_setting ON DELETE CASCADE
);
CREATE INDEX theme_setting_media_media ON theme_setting_media (media_id);

-- Changed files cover those of the folder, for all stores that wear the theme or its children. A revision has all of
-- them, because a page and its styles are often changed together, and half of a change is a broken shop.
CREATE TABLE theme_edit (
  theme    text PRIMARY KEY,
  draft    jsonb,                                       -- {"pages/home.html": "…"}; NULL if nothing is being prepared
  live     int,                                         -- the revision on show; NULL: as the folder has it
  version  int NOT NULL DEFAULT 1
);
CREATE TABLE theme_edit_revision (
  theme         text NOT NULL REFERENCES theme_edit ON DELETE CASCADE,
  number        int NOT NULL,
  files         jsonb NOT NULL,
  published_at  timestamptz NOT NULL,
  published_by  uuid REFERENCES staff_user ON DELETE SET NULL,
  PRIMARY KEY (theme, number)
);
ALTER TABLE theme_edit ADD FOREIGN KEY (theme, live) REFERENCES theme_edit_revision (theme, number);

-- Grows whenever other files come into force. It is read together with the store, as `store.look_version` is.
CREATE TABLE theme_change (
  single   boolean PRIMARY KEY DEFAULT true CHECK (single),
  version  bigint NOT NULL DEFAULT 1
);
INSERT INTO theme_change DEFAULT VALUES;
