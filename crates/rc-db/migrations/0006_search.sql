-- Search and filters of the storefront.
CREATE EXTENSION IF NOT EXISTS btree_gin;               -- a language and words in one index

-- ---------- Lists ----------
-- Which transaction has changed a product last. Every process keeps what is on sale in memory and asks here what is
-- new. There is no reference: a removed product is a change too.
--
-- `category_listing` is not read any more. It stays for the previous version, and the next one will drop it.
CREATE TABLE product_change (
  product_id  uuid PRIMARY KEY,
  changed     xid8 NOT NULL
);
CREATE INDEX product_change_changed ON product_change (changed);

-- ---------- Search ----------
-- PostgreSQL has no rules for Ukrainian and many other languages, so words are made by the application, the same way
-- for products and for queries: see rc_domain::words. Both tables are filled by search::index.
CREATE TABLE product_words (
  product_id  uuid NOT NULL REFERENCES product ON DELETE CASCADE,
  locale      locale_code NOT NULL,
  words       tsvector NOT NULL,                        -- A: the name, B: codes and the brand, C: categories and attributes, D: the summary
  version     int NOT NULL,                             -- of the product that these words are of
  PRIMARY KEY (product_id, locale)
);
CREATE INDEX product_words_found ON product_words USING gin ((locale::text), words);

-- Every word that has ever been in a product, but not numbers: there are millions of them. By it a beginning of a
-- word becomes the word, and a mistake is put right.
CREATE TABLE search_word (
  locale  locale_code NOT NULL,
  word    text NOT NULL,                                -- as it is written, in lower case
  stem    text NOT NULL,                                -- as it stands in product_words
  latin   text NOT NULL,                                -- `futbolka` for `футболка`
  PRIMARY KEY (locale, word)
);
CREATE INDEX search_word_stem  ON search_word (locale, stem);
CREATE INDEX search_word_alike ON search_word USING gin (word gin_trgm_ops, stem gin_trgm_ops);
CREATE INDEX search_word_latin ON search_word USING gin (latin gin_trgm_ops) WHERE latin <> word;
