-- Blocks of modules on pages of the storefront.

-- Answers of modules are kept in memory of every process. When a module says that something of it has changed, a row
-- here tells all of them. An empty tag is everything that the module has said.
CREATE TABLE module_tag (
  module_id   text NOT NULL REFERENCES module ON DELETE CASCADE,
  tag         text NOT NULL,
  dropped_at  timestamptz NOT NULL,
  PRIMARY KEY (module_id, tag)
);
CREATE INDEX module_tag_time ON module_tag (dropped_at);

-- An owner may change texts of modules the same way as those of the theme: 'acme.faq/title'.
ALTER TABLE text_override DROP CONSTRAINT text_override_key_check;
ALTER TABLE text_override ADD CONSTRAINT text_override_key_check
  CHECK (key ~ '^([a-z][a-z0-9-]*\.[a-z][a-z0-9-]*/)?[a-z][a-z0-9-]{0,99}$');
