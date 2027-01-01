// Прогін схеми на справжньому Postgres (PGlite, у пам'яті) і спроби порушити інваріанти.
// Запуск: npm i @electric-sql/pglite && node schema/check.mjs
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { randomUUID as uuid } from 'node:crypto';

const here = dirname(fileURLToPath(import.meta.url));
const base = createRequire(join(process.env.MODULES_DIR ?? process.cwd(), 'x.js'));
const load = async (n) => import(pathToFileURL(base.resolve(n)).href);
const { PGlite } = await load('@electric-sql/pglite');
const { pg_trgm } = await load('@electric-sql/pglite/contrib/pg_trgm');
const { btree_gist } = await load('@electric-sql/pglite/contrib/btree_gist');
const { btree_gin } = await load('@electric-sql/pglite/contrib/btree_gin');

const db = new PGlite({ extensions: { pg_trgm, btree_gist, btree_gin } });
console.log((await db.query('select version()')).rows[0].version.split(' on ')[0]);
// Платформа й основа каталогу вже стали міграціями, решта — проєкт майбутніх етапів.
const migrated = ['0001_platform', '0003_catalog', '0004_storefront', '0006_search', '0007_content', '0008_themes', '0009_brands_and_relations', '0010_module_blocks', '0011_cart', '0012_orders', '0013_payments'].map((f) => join(here, `../crates/rc-db/migrations/${f}.sql`));
for (const f of [...migrated, ...readdirSync(here).filter((f) => f.endsWith('.sql')).sort().map((f) => join(here, f))]) {
  await db.exec(readFileSync(f, 'utf8'));
  console.log('ok   схема', f.split(/[\\/]/).pop());
}
const n = (await db.query(`select count(*)::int n from information_schema.tables where table_schema='public'`)).rows[0].n;
console.log('таблиць:', n);

let failed = 0;
const q = (s, p) => db.query(s, p);
async function accepts(name, fn) {
  try { await db.transaction(fn); console.log('ok  ', name); }
  catch (e) { failed++; console.log('FAIL', name, '→', e.message); }
}
async function rejects(name, pattern, fn) {
  try { await db.transaction(fn); failed++; console.log('FAIL', name, '→ база прийняла порушення'); }
  catch (e) {
    const hit = pattern.test(`${e.message} ${e.constraint ?? ''}`);
    if (!hit) failed++;
    console.log(hit ? 'ok  ' : 'FAIL', name, hit ? '' : '→ інша помилка: ' + e.message);
  }
}

// ---------- Мінімальні дані ----------
const S = uuid(), V = uuid(), V2 = uuid(), T = uuid(), P = uuid(), VAR = uuid(), P2 = uuid(), VAR2 = uuid(), L = uuid(), G = uuid();
await q(`insert into currency values ('UAH',2,true),('JPY',0,true)`);
await q(`insert into country(code) values ('UA')`);
await q(`insert into store(id,code,name,default_locale,default_currency) values ($1,'main','Main','uk','UAH')`, [S]);
await q(`insert into vendor(id,code,name,is_house,status) values ($1,'house','House',true,'active'),($2,'v2','Seller',false,'active')`, [V, V2]);
await q(`insert into tax_class values ($1,'std','Standard')`, [T]);
await q(`insert into product(id,vendor_id,status,tax_class_id) values ($1,$2,'active',$3)`, [P, V, T]);
await q(`insert into variant(id,product_id,sku) values ($1,$2,'SKU-1')`, [VAR, P]);
await q(`insert into product(id,vendor_id,status,tax_class_id) values ($1,$2,'active',$3)`, [P2, V, T]);
await q(`insert into variant(id,product_id,sku) values ($1,$2,'SKU-9')`, [VAR2, P2]);
await q(`insert into stock_location(id,vendor_id,name) values ($1,$2,'Склад')`, [L, V]);
await q(`insert into stock_level(variant_id,location_id,on_hand) values ($1,$2,5)`, [VAR, L]);
await q(`insert into customer_group(id,code,label) values ($1,'retail','{}')`, [G]);

const order = async (tx, { net = 10000, tax = 2000, lineNet = net, lineTax = tax, taxRows = lineTax, source = 'web', shipping = 0, qty = 1 } = {}) => {
  const o = uuid(), so = uuid(), l = uuid();
  await tx.query(`insert into sales_order(id,number,store_id,source,email,locale,currency,address,prices_include_tax,net_minor,tax_minor,total_minor)
    values ($1,$2,$3,$4,'a@example.com','uk','UAH','{}',true,$5,$6,$7)`, [o, o, S, source, net, tax, net + tax]);
  await tx.query(`insert into sub_order(id,order_id,vendor_id) values ($1,$2,$3)`, [so, o, V]);
  await tx.query(`insert into order_line(id,order_id,sub_order_id,variant_id,product_kind,sku,name,qty,unit_price,net_minor,tax_minor,gross_minor,position)
    values ($1,$2,$3,$4,'physical','SKU-1','Товар',$8,120,$5,$6,$7,0)`, [l, o, so, VAR, lineNet, lineTax, lineNet + lineTax, qty]);
  if (taxRows) await tx.query(`insert into order_tax(id,order_id,order_line_id,name,country,percent,base_minor,amount_minor) values ($1,$2,$3,'ПДВ','UA',20,$4,$5)`, [uuid(), o, l, lineNet, taxRows]);
  if (shipping) await tx.query(`insert into order_charge(id,order_id,sub_order_id,kind,name,net_minor,tax_minor,gross_minor,position) values ($1,$2,$3,'shipping','Доставка',$4,0,$4,0)`, [uuid(), o, so, shipping]);
  return { o, so, l };
};
const one = async (tx, sql, p) => (await tx.query(sql, p)).rows[0];
const expect = (what, got, want) => { if (String(got) !== String(want)) throw new Error(`${what}: ${got}, очікували ${want}`); };

// ---------- Склад ----------
await accepts('резерв у межах залишку', (tx) => tx.query(`update stock_level set reserved=reserved+5 where variant_id=$1`, [VAR]));
await rejects('продати більше, ніж є', /no_oversell/, (tx) => tx.query(`update stock_level set reserved=reserved+1 where variant_id=$1`, [VAR]));
await accepts('інвентаризація знайшла менше, ніж зарезервовано', (tx) => tx.query(`update stock_level set on_hand=3 where variant_id=$1`, [VAR]));
await rejects('новий резерв під час нестачі', /no_oversell/, (tx) => tx.query(`update stock_level set reserved=reserved+1 where variant_id=$1`, [VAR]));
await accepts('передзамовлення в межах ліміту', async (tx) => {
  await tx.query(`update stock_level set on_hand=5, backorder_limit=2 where variant_id=$1`, [VAR]);
  await tx.query(`update stock_level set reserved=reserved+2 where variant_id=$1`, [VAR]);
});
await accepts("імпорт від'ємного залишку", (tx) => tx.query(`insert into stock_level(variant_id,location_id,on_hand) values ($1,$2,-3)`, [VAR2, L]));

// ---------- Замовлення ----------
await accepts('замовлення, що сходиться', (tx) => order(tx));
await accepts('замовлення з доставкою', (tx) => order(tx, { net: 15000, lineNet: 10000, shipping: 5000 }));
await rejects('заголовок не дорівнює сумі рядків', /does not add up/, (tx) => order(tx, { lineNet: 9999 }));
await rejects('рядок змінили, заголовок забули', /does not add up/, async (tx) => {
  const { l } = await order(tx);
  await tx.query(`update order_line set net_minor=1,gross_minor=tax_minor+1 where id=$1`, [l]);
});
await rejects('податок рядка не збігається з розкладкою', /tax breakdown/, (tx) => order(tx, { taxRows: 1 }));
await accepts('резерв і залишок завжди сходяться', async (tx) => {
  const { l } = await order(tx, { qty: 4 });
  await tx.query(`update stock_level set on_hand=50, reserved=0 where variant_id=$1`, [VAR]);
  const reserved = async () => Number((await one(tx, `select reserved r from stock_level where variant_id=$1 and location_id=$2`, [VAR, L])).r);
  await tx.query(`insert into stock_reservation(order_line_id,location_id,variant_id,qty) values ($1,$2,$3,4)`, [l, L, VAR]);
  expect('зарезервовано', await reserved(), 4);
  await tx.query(`update stock_reservation set qty=1 where order_line_id=$1`, [l]);
  expect('після часткової відправки', await reserved(), 1);
  await tx.query(`delete from stock_reservation where order_line_id=$1`, [l]);
  expect('після скасування', await reserved(), 0);
});
await rejects('резерв більший за залишок', /no_oversell/, async (tx) => {
  const { l } = await order(tx, { qty: 999 });
  await tx.query(`insert into stock_reservation(order_line_id,location_id,variant_id,qty) values ($1,$2,$3,999)`, [l, L, VAR]);
});
await rejects('видалити варіант, який продавали', /order_line_variant_id_fkey/, async (tx) => { await order(tx); await tx.query(`delete from variant where id=$1`, [VAR]); });
await accepts('імпортоване замовлення з копійчаною різницею', (tx) => order(tx, { lineNet: 9999, source: 'import' }));

// ---------- Оплата ----------
const pay = async (tx, o, amount = 12000, purpose = 'order') => {
  const id = uuid();
  await tx.query(`insert into payment(id,order_id,module_id,name,purpose,currency,amount_minor) values ($1,$2,'core.test','x',$3,'UAH',$4)`, [id, o, purpose, amount]);
  return id;
};
const txn = (tx, p, kind, amount, { state = 'succeeded', origin = 'provider', ref = uuid() } = {}) =>
  tx.query(`insert into payment_transaction(id,payment_id,origin,kind,state,amount_minor,provider_ref,idempotency_key,actor) values ($1,$2,$3,$4,$5,$6,$7,$8,'system')`, [uuid(), p, origin, kind, state, amount, ref, uuid()]);
await rejects('наша команда списує більше за платіж', /capture exceeds/, async (tx) => txn(tx, await pay(tx, (await order(tx)).o), 'capture', 12001, { origin: 'core', state: 'pending' }));
await rejects('два повернення разом більші за списане', /refund exceeds/, async (tx) => {
  const p = await pay(tx, (await order(tx)).o); await txn(tx, p, 'capture', 5000);
  for (const x of [3000, 3000]) await txn(tx, p, 'refund', x, { origin: 'core', state: 'pending' });
});
await accepts('пізня відповідь про наше повернення записується, навіть якщо власник уже повернув сам', async (tx) => {
  const p = await pay(tx, (await order(tx)).o); await txn(tx, p, 'capture', 5000);
  await txn(tx, p, 'refund', 4000, { origin: 'core', state: 'pending', ref: null }); await txn(tx, p, 'refund', 5000);
  await tx.query(`update payment_transaction set state='succeeded' where payment_id=$1 and origin='core'`, [p]);
  expect('повернено', (await one(tx, `select refunded_minor r from payment where id=$1`, [p])).r, 9000);
});
await rejects('повернути те, що вже забрав банк', /refund exceeds/, async (tx) => {
  const p = await pay(tx, (await order(tx)).o); await txn(tx, p, 'capture', 5000); await txn(tx, p, 'chargeback', 5000);
  await txn(tx, p, 'refund', 1000, { origin: 'core', state: 'pending' });
});
await accepts('відпущене більше не заблоковане', async (tx) => {
  const p = await pay(tx, (await order(tx)).o); await txn(tx, p, 'authorize', 12000); await txn(tx, p, 'void', 12000);
  expect('заблоковано', (await one(tx, `select authorized_minor a from payment where id=$1`, [p])).a, 0);
});
await accepts('запізніле «списано» не стирає повернення', async (tx) => {
  const p = await pay(tx, (await order(tx)).o);
  await txn(tx, p, 'capture', 12000, { ref: 'ch_1' }); await txn(tx, p, 'refund', 5000, { ref: 're_1' });
  await tx.query(`insert into payment_transaction(id,payment_id,origin,kind,state,amount_minor,provider_ref,actor) values ($1,$2,'provider','capture','succeeded',12000,'ch_1','system') on conflict do nothing`, [uuid(), p]);
  const x = await one(tx, `select * from payment where id=$1`, [p]);
  expect('списано', x.captured_minor, 12000); expect('повернено', x.refunded_minor, 5000);
});
await accepts('переплату й чарджбек записано як факт', async (tx) => {
  const p = await pay(tx, (await order(tx)).o); await txn(tx, p, 'capture', 13000); await txn(tx, p, 'chargeback', 13000);
  expect('чарджбек', (await one(tx, `select charged_back_minor c from payment where id=$1`, [p])).c, 13000);
});
await accepts('збереження картки з нульовою сумою', async (tx) => pay(tx, (await order(tx)).o, 0, 'setup'));
await rejects('звичайний платіж на нуль', /payment_amount/, async (tx) => pay(tx, (await order(tx)).o, 0));
const hook = (tx, size = 0) => tx.query(`insert into provider_event(id,module_id,store_id,headers,body) values ($1,'m',$2,'[]',$3)`, [uuid(), S, Buffer.alloc(size)]);
await accepts('повідомлення провайдера зберігається до перевірки підпису', async (tx) => { await hook(tx); await hook(tx); });
await rejects('повідомлення, більше за дозволене', /provider_event_body_check/, (tx) => hook(tx, 300000));

// ---------- Відвантаження, повернення товару й коштів ----------
const ship = async (tx, so, l, qty, refused = 0) => {
  const s = uuid(); await tx.query(`insert into shipment(id,sub_order_id,state) values ($1,$2,'in_transit')`, [s, so]);
  await tx.query(`insert into shipment_line(shipment_id,sub_order_id,order_line_id,qty,refused_qty) values ($1,$2,$3,$4,$5)`, [s, so, l, qty, refused]);
};
const ret = async (tx, so, l, qty) => {
  const x = uuid(); await tx.query(`insert into return_request(id,number,sub_order_id) values ($1,$2,$3)`, [x, x, so]);
  await tx.query(`insert into return_line(return_id,sub_order_id,order_line_id,qty) values ($1,$2,$3,$4)`, [x, so, l, qty]);
};
await rejects('відвантажити більше, ніж замовлено', /shipped more/, async (tx) => { const { so, l } = await order(tx, { qty: 2 }); await ship(tx, so, l, 2); await ship(tx, so, l, 1); });
await rejects('повернути ту саму одиницю двома заявками', /returned more/, async (tx) => { const { so, l } = await order(tx); await ret(tx, so, l, 1); await ret(tx, so, l, 1); });
await rejects('рядок чужого замовлення в заявці', /return_line_sub_order_id_order_line_id_fkey/, async (tx) => { const a = await order(tx), b = await order(tx); await ret(tx, a.so, b.l, 1); });
await accepts('покупець забрав одну річ із двох', async (tx) => {
  const { so, l } = await order(tx, { qty: 2 }); await ship(tx, so, l, 2, 1); await tx.query(`update order_line set cancelled_qty=1 where id=$1`, [l]);
});

// ---------- Баланси ----------
const acc = async (tx, kind, neg, bal = 0, unit = 'UAH') => {
  const id = uuid();
  await tx.query(`insert into ledger_account(id,kind,owner_id,unit,allow_negative,balance) values ($1,$2,$3,$4,$5,$6)`, [id, kind, uuid(), unit, neg, bal]);
  return id;
};
const post = async (tx, entries, ref = uuid()) => {
  const t = uuid();
  await tx.query(`insert into ledger_transaction(id,kind,ref_kind,ref_id) values ($1,'test','test',$2)`, [t, ref]);
  for (const [a, m] of entries) await tx.query(`insert into ledger_entry(transaction_id,account_id,amount) values ($1,$2,$3)`, [t, a, m]);
};
await accepts('збалансована проводка міняє баланс', async (tx) => {
  const card = await acc(tx, 'gift_card', false), clear = await acc(tx, 'clearing', true);
  await post(tx, [[card, 500], [clear, -500]]);
  const b = (await tx.query(`select balance from ledger_account where id=$1`, [card])).rows[0].balance;
  if (Number(b) !== 500) throw new Error('баланс ' + b);
});
await rejects('незбалансована проводка', /not balanced/, async (tx) => post(tx, [[await acc(tx, 'gift_card', false), 500]]));
await rejects('гривні проти балів', /not balanced/, async (tx) =>
  post(tx, [[await acc(tx, 'loyalty', true, 0, 'points'), 500], [await acc(tx, 'clearing', true), -500]]));
await rejects('витратити з картки більше, ніж на ній', /no_overdraft/, async (tx) =>
  post(tx, [[await acc(tx, 'gift_card', false, 100), -101], [await acc(tx, 'clearing', true), 101]]));
await rejects('та сама операція проведена двічі', /ledger_transaction_kind/, async (tx) => {
  const a = await acc(tx, 'gift_card', true), b = await acc(tx, 'clearing', true), ref = uuid();
  await post(tx, [[a, 1], [b, -1]], ref); await post(tx, [[a, 1], [b, -1]], ref);
});
await rejects('переписати проводку', /append-only/, async (tx) => {
  const a = await acc(tx, 'gift_card', true), b = await acc(tx, 'clearing', true);
  await post(tx, [[a, 1], [b, -1]]); await tx.query(`update ledger_entry set amount=2 where account_id=$1`, [a]);
});

// ---------- Купони, адреси, каталог ----------
const promo = async (tx, total, perCustomer) => {
  const p = uuid(); await tx.query(`insert into promotion(id,name,label,effect,limit_total,limit_per_customer) values ($1,'x','{}','{}',$2,$3)`, [p, total, perCustomer]); return p;
};
const redeem = async (tx, p, who) => {
  const { o } = await order(tx); await tx.query(`insert into promotion_redemption(order_id,promotion_id,customer_key) values ($1,$2,$3)`, [o, p, who]); return o;
};
await rejects('купон понад загальний ліміт', /promotion_check/, async (tx) => { const p = await promo(tx, 1, null); await redeem(tx, p, 'a'); await redeem(tx, p, 'b'); });
await rejects('купон понад ліміт на покупця', /promotion_customer_limit/, async (tx) => { const p = await promo(tx, 9, 1); await redeem(tx, p, 'a'); await redeem(tx, p, 'a'); });
await accepts('подвійне звільнення купона не збиває лічильник', async (tx) => {
  const p = await promo(tx, 1, 1), o = await redeem(tx, p, 'a');
  for (let i = 0; i < 2; i++) await tx.query(`update promotion_redemption set state='released' where order_id=$1`, [o]);
  expect('використань', (await one(tx, `select used_total u from promotion where id=$1`, [p])).u, 0);
  await redeem(tx, p, 'a');
});
const address = async (tx, path, e, locale) => {
  await tx.query(`insert into url_path(store_id,path,entity_kind,entity_id) values ($1,$2,'product',$3)`, [S, path, e]);
  if (locale) await tx.query(`insert into url_canonical(entity_id,store_id,locale,path) values ($1,$2,$3,$4)`, [e, S, locale, path]);
};
await rejects('дві сутності на одному URL, навіть у різних мовах', /url_path_pkey/, async (tx) => { await address(tx, 'telefon', uuid(), 'uk'); await address(tx, 'telefon', uuid(), 'en'); });
await rejects('два канонічні URL однієї сутності', /url_canonical_pkey/, async (tx) => { const e = uuid(); await address(tx, 'a', e, 'uk'); await address(tx, 'b', e, 'uk'); });
await rejects('канонічний URL, що належить іншій сутності', /url_canonical_path/, async (tx) => {
  await address(tx, 'a', uuid(), 'uk'); await tx.query(`insert into url_canonical(entity_id,store_id,locale,path) values ($1,$2,'uk','a')`, [uuid(), S]);
});
await accepts('старий URL лишається для 301', async (tx) => { const e = uuid(); await address(tx, 'old', e); await address(tx, 'new', e, 'uk'); });
await rejects('дві однакові комбінації опцій', /variant_product_id_option_signature_key/, (tx) => tx.query(`insert into variant(id,product_id,sku) values ($1,$2,'SKU-2')`, [uuid(), P]));
await rejects('другий «домашній» продавець', /vendor_single_house/, (tx) => tx.query(`insert into vendor(id,code,name,is_house) values ($1,'h2','H2',true)`, [uuid()]));
await rejects('два налаштування з одним ключем для всіх магазинів', /setting_/, async (tx) => {
  for (let i = 0; i < 2; i++) await tx.query(`insert into setting(store_id,namespace,key,value) values (null,'core','k','1')`);
});
await rejects('два покупці з одним e-mail у різному регістрі', /customer_email/, async (tx) => {
  for (const e of ['a@x.ua', 'A@x.ua']) await tx.query(`insert into customer(id,group_id,email) values ($1,$2,$3)`, [uuid(), G, e]);
});

await rejects('значення чужої опції у варіанті', /variant_option_value/, async (tx) => {
  const t1 = uuid(), t2 = uuid(), v2 = uuid();
  await tx.query(`insert into option_type(id,code,label) values ($1,'color','{}'),($2,'size','{}')`, [t1, t2]);
  await tx.query(`insert into option_value(id,option_type_id,code,label) values ($1,$2,'xl','{}')`, [v2, t2]);
  await tx.query(`insert into product_option(product_id,option_type_id) values ($1,$2)`, [P, t1]);
  await tx.query(`insert into variant_option_value(product_id,variant_id,option_type_id,option_value_id) values ($1,$2,$3,$4)`, [P, VAR, t1, v2]);
});
await accepts('стара адреса OpenCart веде на іншу мову', (tx) => tx.query(`insert into url_redirect(id,store_id,path,target_locale,entity_kind,entity_id) values ($1,$2,'phone','en','product',$3)`, [uuid(), S, P]));
await accepts('дві мови на окремих доменах без префіксів', async (tx) => {
  for (const [h, l] of [['shop.ua', 'uk'], ['shop.com', 'en']]) {
    await tx.query(`insert into store_domain(host,store_id) values ($1,$2)`, [h, S]);
    await tx.query(`insert into store_locale(store_id,locale,host) values ($1,$2,$3)`, [S, l, h]);
  }
});

// ---------- Черга, події, модулі ----------
await accepts('задача стає в чергу, поки така сама виконується', async (tx) => {
  await tx.query(`insert into job(id,kind,payload,unique_key,status) values ($1,'reindex','{}','p5','running')`, [uuid()]);
  await tx.query(`insert into job(id,kind,payload,unique_key) values ($1,'reindex','{}','p5')`, [uuid()]);
});
await accepts('друга подія сутності чекає на першу', async (tx) => {
  const agg = uuid();
  for (const [i, k, wait] of [[1, 'order.placed', '5 min'], [2, 'order.cancelled', '0 min']]) {
    const e = uuid();
    await tx.query(`insert into event_outbox(id,kind,aggregate_kind,aggregate_id,sequence,payload) values ($1,$2,'order',$3,$4,'{}')`, [e, k, agg, i]);
    await tx.query(`insert into event_delivery(event_id,subscriber,aggregate_id,sequence,next_attempt_at) values ($1,'module:crm',$2,$3,now()+$4::interval)`, [e, agg, i, wait]);
  }
  const due = await tx.query(`select 1 from event_delivery d where status='pending' and next_attempt_at<=now() and not exists
    (select 1 from event_delivery p where p.status='pending' and p.subscriber=d.subscriber and p.aggregate_id=d.aggregate_id and p.sequence<d.sequence)`);
  expect('готових до доставки', due.rows.length, 0);
});
await accepts('видалений модуль зберігає дані', async (tx) => {
  await tx.query(`insert into module_package(module_id,version,sha256,storage_key,manifest) values ('acme.x','1','','k','{}')`);
  await tx.query(`insert into module(id,version,api_version,state,manifest) values ('acme.x','1','1.0','active','{}')`);
  await tx.query(`insert into module_kv(module_id,key,value) values ('acme.x','k','')`);
  await tx.query(`update module set state='uninstalled' where id='acme.x'`);
  expect('записів', (await one(tx, `select count(*) c from module_kv`)).c, 1);
});
await accepts('різні ключі доставки у двох продавців', async (tx) => {
  for (const v of [V, V2]) await tx.query(`insert into secret(store_id,vendor_id,namespace,key,key_id,nonce,ciphertext) values ($1,$2,'module.acme.x','api','k1','','')`, [S, v]);
});
await rejects('період підписки списано двічі', /subscription_cycle_pkey/, async (tx) => {
  const { o } = await order(tx), c = uuid(), pl = uuid(), plan = uuid(), sub = uuid();
  await tx.query(`insert into customer(id,group_id,email) values ($1,$2,'s@x.ua')`, [c, G]);
  await tx.query(`insert into price_list(id,code,name,kind,currency,prices_include_tax) values ($1,'subs','s','base','UAH',true)`, [pl]);
  await tx.query(`insert into subscription_plan(id,label,interval_unit,interval_count,price_list_id) values ($1,'{}','month',1,$2)`, [plan, pl]);
  await tx.query(`insert into subscription(id,store_id,customer_id,plan_id,origin_order_id,state,terms,anchor_at) values ($1,$2,$3,$4,$5,'active','{}',now())`, [sub, S, c, plan, o]);
  for (let i = 0; i < 2; i++) await tx.query(`insert into subscription_cycle(subscription_id,number,period,state) values ($1,1,tstzrange(now(),now()+interval '1 month'),'pending')`, [sub]);
});

// ---------- Чи тримає SET ROLE модуль у його схемі ----------
await q(`create role mod_acme nologin`);
await q(`create schema mod_acme authorization mod_acme`);
const roleTest = await db.transaction(async (tx) => {
  await tx.query(`set local role mod_acme`);
  await tx.query(`savepoint s`);
  let inside = 'прочитав';
  try { await tx.query(`select * from public.customer`); } catch { inside = 'відмова'; await tx.query(`rollback to s`); }
  await tx.query(`select set_config('role','none',true)`);
  let after = 'відмова';
  try { await tx.query(`select * from public.customer`); after = 'ПРОЧИТАВ'; } catch { /* ізоляція встояла */ }
  return { inside, after };
});
console.log(`факт  SET ROLE: до втечі — ${roleTest.inside}, після set_config('role','none') — ${roleTest.after}`);

await q(`create role mod_login login`);
await q(`set session authorization mod_login`);
await q(`select set_config('role','none',false)`);
let own = 'відмова';
try { await q(`select * from public.customer`); own = 'ПРОЧИТАВ'; } catch { /* ізоляція встояла */ }
await q(`reset session authorization`);
console.log(`факт  власний користувач БД: після set_config('role','none') — ${own}`);
if (own !== 'відмова') failed++;

console.log(failed ? `\nПРОВАЛЕНО: ${failed}` : '\nУсі перевірки пройдено');
process.exit(failed ? 1 : 0);
