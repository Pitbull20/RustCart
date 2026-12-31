-- no-transaction
-- For sorting by name: the table itself is wide because of descriptions. It is large, so writing to it must not wait.
CREATE INDEX CONCURRENTLY product_translation_name ON product_translation (locale, product_id) INCLUDE (name);
