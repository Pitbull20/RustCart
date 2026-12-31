-- A big shop for measurements: psql -v products=100000 -f dev/big-catalog.sql
-- Five languages, two stores and currencies, 300 categories, 200 brands; every third product has six variants.
-- Needs an empty, migrated database. Written straight into tables, because through commands it would take an hour.
\set ON_ERROR_STOP on
begin;
create function pg_temp.id() returns uuid language sql volatile as 'select uuidv7()';
create temp table words as select * from (values
  (0, 'Футболка', 'T-shirt'), (1, 'Сорочка', 'Shirt'), (2, 'Куртка', 'Jacket'), (3, 'Навушники', 'Headphones'), (4, 'Чайник', 'Kettle'),
  (5, 'Ліхтар', 'Torch'), (6, 'Рюкзак', 'Backpack'), (7, 'Килимок', 'Mat'), (8, 'Годинник', 'Watch'), (9, 'Лампа', 'Lamp'),
  (10, 'Стілець', 'Chair'), (11, 'Кросівки', 'Sneakers')) w(n, uk, en);
create temp table kinds as select * from (values
  (0, 'дорожня', 'travel'), (1, 'бавовняна', 'cotton'), (2, 'легка', 'light'), (3, 'чорна', 'black'), (4, 'дитяча', 'kids'), (5, 'спортивна', 'sport'),
  (6, 'класична', 'classic')) k(n, uk, en);
create temp table langs as select * from (values ('uk', 0), ('en', 1), ('pl', 2), ('de', 3), ('fr', 4)) l(l, n);

update currency set enabled = true where code in ('UAH', 'EUR');
insert into store (id, code, name, default_locale, default_currency) values (pg_temp.id(), 'main', 'Main', 'uk', 'UAH'), (pg_temp.id(), 'eu', 'EU', 'en', 'EUR');
insert into store_locale (store_id, locale, url_prefix, position)
  select s.id, l.l, case when l.l = s.default_locale then '' else l.l end, l.n from store s, langs l;
insert into store_currency (store_id, currency) select s.id, c from store s, unnest(array['UAH', 'EUR']) c;
insert into price_list (id, code, name, kind, currency) select pg_temp.id(), 'base-' || lower(c), 'Base', 'base', c from unnest(array['UAH', 'EUR']) c;
insert into vendor (id, code, name, is_house, status) values (pg_temp.id(), 'house', 'House', true, 'active');
insert into brand (id, name) select pg_temp.id(), 'Brand ' || n from generate_series(1, 200) n;

-- 10 roots, 5 in each, 5 in each of those.
create temp table tree as select pg_temp.id() as id, n, case when n <= 10 then null when n <= 60 then (n - 11) / 5 + 1 else (n - 61) / 5 + 11 end as parent
  from generate_series(1, 310) n;
insert into category (id, parent_id, path, position)
  select t.id, p.id, array_remove(array[pp.id, p.id, t.id], null), t.n from tree t left join tree p on p.n = t.parent left join tree pp on pp.n = p.parent order by t.n;
insert into category_translation (category_id, locale, name) select t.id, l.l, 'Категорія ' || t.n || ' ' || l.l from tree t, langs l;
insert into category_store select t.id, s.id from tree t, store s;

insert into option_type (id, code, label) values (pg_temp.id(), 'size', '{"uk": "Розмір"}'), (pg_temp.id(), 'color', '{"uk": "Колір"}');
insert into option_value (id, option_type_id, code, label, position)
  select pg_temp.id(), t.id, t.code || n, jsonb_build_object('uk', t.code || ' ' || n), n from option_type t, generate_series(1, 20) n;
insert into attribute (id, code, kind, label, filterable, position) values
  (pg_temp.id(), 'power', 'number', '{"uk": "Потужність"}', true, 0), (pg_temp.id(), 'material', 'enum', '{"uk": "Матеріал"}', true, 1);
insert into attribute_choice (id, attribute_id, code, label, position)
  select pg_temp.id(), a.id, 'm' || n, jsonb_build_object('uk', 'Матеріал ' || n), n from attribute a, generate_series(1, 15) n where a.code = 'material';

create temp table p as select pg_temp.id() as id, n, n % 3 = 0 as many from generate_series(1, :products) n;
create index on p (n);
insert into product (id, vendor_id, status, brand_id, tax_class_id, created_at, updated_at)
  select p.id, v.id, case when p.n % 20 = 0 then 'draft' when p.n % 33 = 0 then 'archived' else 'active' end, b.id, t.id, now() - (:products - p.n) * interval '1 minute', now() - (p.n * 7919 % :products) * interval '1 minute'
  from p join (select id, row_number() over () - 1 as n from brand) b on b.n = p.n % 200, vendor v, tax_class t;
insert into product_translation (product_id, locale, name, description_html)
  select p.id, l.l, concat_ws(' ', case when l.l = 'uk' then w.uk else w.en end, case when l.l = 'uk' then k.uk else k.en end, l.l, p.n), '<p>' || repeat('Опис товару, який хтось справді написав. ', 12) || '</p>'
  from p join words w on w.n = p.n % 12 join kinds k on k.n = p.n / 12 % 7, langs l;
insert into product_store (store_id, product_id) select s.id, p.id from p, store s where s.code = 'main' or p.n % 2 = 0;
insert into product_category (product_id, category_id, is_primary) select p.id, t.id, true from p join tree t on t.n = 61 + p.n % 250;
insert into product_category (product_id, category_id) select p.id, t.id from p join tree t on t.n = 1 + p.n % 60;
insert into product_option select p.id, t.id, case t.code when 'size' then 0 else 1 end from p, option_type t where p.many;
create temp table v as select pg_temp.id() as id, p.id as product_id, p.n, p.many, x from p, generate_series(0, case when p.many then 5 else 0 end) x;
insert into variant (id, product_id, sku, option_signature, position) select id, product_id, 'SKU-' || n || case when many then '-' || x else '' end, case when many then x::text else '' end, x from v;
insert into variant_option_value (product_id, variant_id, option_type_id, option_value_id)
  select v.product_id, v.id, o.option_type_id, o.id from v join option_value o on o.position = case o.code ~ '^size' when true then 1 + x % 3 else 1 + x / 3 end where v.many;
insert into variant_code select id, 'ean', '482' || lpad((n * 10 + x)::text, 10, '0') from v;
insert into price (variant_id, price_list_id, amount) select v.id, l.id, case l.currency when 'UAH' then 50 + n % 5000 + 0.90 else 1 + n % 120 + 0.50 end from v, price_list l;
insert into product_attribute (product_id, attribute_id, value_number) select p.id, a.id, 100 + p.n % 900 from p, attribute a where a.code = 'power';
insert into product_attribute (product_id, attribute_id, choice_id) select p.id, c.attribute_id, c.id from p join attribute_choice c on c.position = 1 + p.n % 15;
update product x set title = t.name, search_text = concat_ws(' ', a.names, b.name, s.skus, s.codes)
  from product_translation t, (select product_id, string_agg(name, ' ') names from product_translation group by 1) a, brand b,
       (select v.product_id, string_agg(v.sku, ' ') skus, string_agg(c.value, ' ') codes from variant v join variant_code c on c.variant_id = v.id group by 1) s
  where t.product_id = x.id and t.locale = 'uk' and a.product_id = x.id and b.id = x.brand_id and s.product_id = x.id;
commit;
vacuum analyze;
select count(*) as products, (select count(*) from variant) as variants, (select count(*) from product_translation) as texts, pg_size_pretty(pg_database_size(current_database())) as size from product;
