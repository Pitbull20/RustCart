//! A cart becomes an order.
//!
//! Everything is counted again inside of the transaction, with the goods locked: if what comes out is not what the
//! customer has seen, they are shown the new sum instead of paying it.

use super::payment::Offers;
use super::{Address, Letter, Step, emit, record, settle, write_letter};
use crate::access::{Permission, Scope};
use crate::auth::{throttle, token_hash};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx};
use crate::promotion::{customer_key, lookup};
use crate::selling::{self, PaymentKind, PaymentMethod, ShippingKind};
use crate::storefront::Visit;
use crate::storefront::checkout::{Counted, Form, count, mailbox};
use rc_domain::picking::{Shelf, pick};
use rc_domain::quote::ChargeKind;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub struct PlaceOrder {
    pub v: Visit,
    /// Of the cart.
    pub token: String,
    pub form: Form,
    /// From the page where the button has been pressed.
    pub seen: String,
    /// What can be paid with now, see [`super::payment::Till::offers`].
    pub offers: Offers,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub order: Uuid,
    /// The button has been pressed twice, and this is the order of the first time.
    pub again: bool,
    /// It has to be paid right now.
    pub to_pay: bool,
}
impl Command for PlaceOrder {
    type Output = Placed;
    const NAME: &'static str = "order.place";
    const PERMISSION: Permission = Permission::Anyone;
    // The order has a history of its own.
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Placed> {
        let store = self.v.front.id;
        let cart = sqlx::query!(
            "select id, codes, order_id from cart where token_hash = $1 and store_id = $2 for update",
            &token_hash(&self.token)[..],
            store
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or_else(changed)?;
        if let Some(order) = cart.order_id {
            let to_pay = sqlx::query_scalar!("select awaits_money and state = 'open' as \"w!\" from sales_order where id = $1", order);
            return Ok(Placed { order, again: true, to_pay: to_pay.fetch_one(&mut *ctx.db).await? });
        }
        // There may be hundreds of areas in it, and others need not wait while they are read.
        let selling = selling::load(&mut *ctx.db, store, true).await?;
        // Everybody locks goods in the same order, so nobody waits for each other in a circle. From here on nobody else
        // sells or counts them, and what is read next stays true.
        sqlx::query!(
            "select v.id from variant v where v.id in (select variant_id from cart_line where cart_id = $1) order by v.id for no key update",
            cart.id
        )
        .fetch_all(&mut *ctx.db)
        .await?;
        let v = self.v.at(ctx.now);
        let c = count(&mut *ctx.db, &v, selling, cart.id, &cart.codes, self.form.clone().tidy(), &self.offers).await?;
        if !c.basket.ready() {
            return Err(changed());
        }
        if let Some((field, code)) = c.problems().into_iter().next() {
            return Err(AppError::invalid(code, field, "the order is not complete"));
        }
        if c.seen() != self.seen {
            return Err(another_sum());
        }
        let email = mailbox(&c.form.email).ok_or_else(|| AppError::invalid("bad_email", "email", "not an e-mail address"))?;
        throttle::orders(&mut *ctx.db, ctx.who, &email, ctx.now).await?;
        let order = Uuid::now_v7();
        write(ctx, &v, order, &email, &c).await?;
        reserve(ctx, order).await?;
        redeem(ctx, &v, order, &email, &c).await?;
        sqlx::query!("update cart set order_id = $2, updated_at = $3 where id = $1", cart.id, order, ctx.now as _)
            .execute(&mut *ctx.db)
            .await?;
        // Whoever goes to a bank may come back and want something else. Until they have paid, nobody hears of the order, and
        // what has been typed is kept.
        let to_pay = c.pays().is_some_and(|p| p.kind == PaymentKind::Module);
        record(ctx, order, Step { kind: "placed", customer_visible: true, message: "", data: json!({}) }).await?;
        if !to_pay {
            sqlx::query!("delete from checkout where cart_id = $1", cart.id).execute(&mut *ctx.db).await?;
            write_letter(ctx, order, Letter::Placed, None).await?;
            write_letter(ctx, order, Letter::NewOrder, None).await?;
        }
        if c.quote.gross.is_zero() {
            // There is nothing to pay, and maybe nothing to bring: then it is over already.
            settle(ctx, order).await?;
        }
        // Orders of one store wait for each other here, so it is the last thing to do.
        let number = number(ctx, store, &c.selling.input.order_prefix).await?;
        // Its digits too: that is how a number with a dash is looked for.
        let found_by = format!("{number} {} ", number.chars().filter(char::is_ascii_digit).collect::<String>());
        sqlx::query!("update sales_order set number = $2, search_text = lower($3 || search_text) where id = $1", order, number, found_by)
            .execute(&mut *ctx.db)
            .await?;
        if !to_pay {
            emit(ctx, order, &number, store, "order.placed").await?;
        }
        Ok(Placed { order, again: false, to_pay })
    }
}
fn another_sum() -> AppError {
    AppError::conflict("quote_changed", "it costs another sum now")
}
/// Somebody has bought the last one, or the owner has changed something.
fn changed() -> AppError {
    AppError::conflict("cart_changed", "something in the cart has changed")
}
async fn number(ctx: &mut Ctx<'_>, store: Uuid, prefix: &str) -> Result<String> {
    // Another prefix may lead to a number that has been given already: `1` and 1001 are `11001`. Then the next free one is
    // looked for, and the counter stays behind it. That is a long way, so it is gone only if there is nothing nearer.
    let n = sqlx::query_scalar!(
        "with s as (insert into number_series as s (code, next) values ($1, 1001) on conflict (code) do update set next = s.next returning next)
         select coalesce(
            (select s.next where not exists (select from sales_order o where o.store_id = $2 and o.number = $3 || s.next)),
            (select n from generate_series(s.next + 1, s.next + 100000) n
             where not exists (select from sales_order o where o.store_id = $2 and o.number = $3 || n) order by n limit 1)) as \"n!\"
         from s",
        format!("order:{store}"),
        store,
        prefix
    );
    let n = n.fetch_one(&mut *ctx.db).await?;
    sqlx::query!("update number_series set next = $2 where code = $1", format!("order:{store}"), n.saturating_add(1))
        .execute(&mut *ctx.db)
        .await?;
    Ok(format!("{prefix}{n}"))
}

/// Only what the last page has asked for: the form also keeps what was typed for another way of delivery.
fn address(c: &Counted) -> Address {
    let (f, asks) = (&c.form, c.asks());
    let asked = |how: &str, text: &String| if how == "no" { String::new() } else { text.clone() };
    let person = Address { name: f.name.clone(), company: f.company.clone(), tax_number: f.tax_number.clone(), ..Default::default() };
    match c.shipping().map(|m| m.kind) {
        Some(kind @ ShippingKind::Address) => Address {
            kind: kind.key().into(),
            country: f.country.clone(),
            region: asked(asks.region, &f.region),
            city: f.city.clone(),
            postcode: asked(asks.postcode, &f.postcode),
            line1: f.line1.clone(),
            line2: f.line2.clone(),
            ..person
        },
        Some(kind @ ShippingKind::Branch) => Address {
            kind: kind.key().into(),
            country: f.country.clone(),
            region: asked(asks.region, &f.region),
            city: f.city.clone(),
            // It is where the customer lives, and the post office is somewhere else. It is kept if the price came from it.
            postcode: if asks.postcode == "needed" { f.postcode.clone() } else { String::new() },
            line1: f.branch.clone(),
            ..person
        },
        Some(ShippingKind::Pickup) => Address { kind: "pickup".into(), ..person },
        None => Address { kind: "none".into(), country: f.country.clone(), ..person },
    }
}

/// Columns of a table, to write all rows at once.
#[derive(Default)]
struct Taxes {
    line: Vec<Option<Uuid>>,
    charge: Vec<Option<Uuid>>,
    name: Vec<String>,
    country: Vec<String>,
    percent: Vec<Decimal>,
    base: Vec<i64>,
    amount: Vec<i64>,
}

async fn write(ctx: &mut Ctx<'_>, v: &Visit, order: Uuid, email: &str, c: &Counted) -> Result<()> {
    let (q, f) = (&c.quote, &c.form);
    let paid = c.pays();
    let phone = if c.selling.input.ask_phone == "no" { "" } else { &f.phone };
    sqlx::query!(
        "insert into sales_order (id, number, store_id, source, email, phone, locale, currency, payment_status, fulfillment_status, address, comment,
            shipping_method_id, payment_method_id, prices_include_tax, net_minor, tax_minor, total_minor, customer_ip, search_text, payment_due_at, placed_at, updated_at,
            shipping_note, awaits_money)
         select $1, $1::uuid::text, $2, 'web', $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18,
            -- Until the end of that day where the store is: a page that says «pay by the fourth» means all of the fourth.
            case when $22 then $20::timestamptz + $23::int * interval '1 minute'
                 else (date_trunc('day', $20::timestamptz at time zone s.timezone) + ($19::int + 1) * interval '1 day' - interval '1 second') at time zone s.timezone end,
            $20, $20, $21, $22
         from store s where s.id = $2",
        order,
        v.front.id,
        email,
        phone,
        &v.locale as _,
        v.currency.code() as _,
        if q.gross.is_zero() { "paid" } else { "unpaid" },
        if c.delivery { "unfulfilled" } else { "not_required" },
        serde_json::to_value(address(c))?,
        f.comment,
        f.shipping,
        paid.map(|p| p.id),
        v.shows_tax(),
        q.net.minor(),
        q.tax.minor(),
        q.gross.minor(),
        ctx.who.ip.map(sqlx::types::ipnetwork::IpNetwork::from) as _,
        // A phone is looked for by its digits.
        [&f.name, &f.company, email, &phone.chars().filter(char::is_ascii_digit).collect::<String>()].map(String::from).join(" "),
        paid.and_then(|p| p.hold_days),
        ctx.now as _,
        serde_json::to_value(c.shipping().filter(|m| m.kind == ShippingKind::Pickup).map(|m| &m.note).unwrap_or(&Default::default()))?,
        paid.is_some_and(|p| p.kind == PaymentKind::Module),
        paid.and_then(|p| p.hold_minutes)
    )
    .execute(&mut *ctx.db)
    .await?;
    let part = Uuid::now_v7();
    sqlx::query!("insert into sub_order (id, order_id, vendor_id) select $1, $2, id from vendor where is_house", part, order)
        .execute(&mut *ctx.db)
        .await?;
    let mut taxes = Taxes::default();
    lines(ctx, order, part, c, v, &mut taxes).await?;
    charges(ctx, order, part, c, &mut taxes).await?;
    sqlx::query!(
        "insert into order_tax (id, order_id, order_line_id, order_charge_id, name, country, percent, base_minor, amount_minor)
         select gen_random_uuid(), $1, l, c, n, nullif(k, ''), p, b, a
         from unnest($2::uuid[], $3::uuid[], $4::text[], $5::text[], $6::numeric[], $7::bigint[], $8::bigint[]) x(l, c, n, k, p, b, a)",
        order,
        &taxes.line as _,
        &taxes.charge as _,
        &taxes.name,
        &taxes.country,
        &taxes.percent,
        &taxes.base,
        &taxes.amount
    )
    .execute(&mut *ctx.db)
    .await?;
    if let Some(p) = paid {
        sqlx::query!(
            "insert into payment (id, order_id, module_id, name, currency, amount_minor, state, created_at, instructions, method)
             values ($1, $2, $3, $4, $5, $6, $9, $7, $8, $10)",
            Uuid::now_v7(),
            order,
            taken_by(p),
            v.said(&p.label).text,
            v.currency.code() as _,
            q.gross.minor(),
            ctx.now as _,
            serde_json::to_value(&p.instructions)?,
            if p.kind == PaymentKind::Module { "created" } else { "pending" },
            p.method
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    Ok(())
}
fn taken_by(p: &PaymentMethod) -> String {
    p.provider.clone().unwrap_or_else(|| format!("core.{}", p.kind.key()))
}
async fn lines(ctx: &mut Ctx<'_>, order: Uuid, part: Uuid, c: &Counted, v: &Visit, taxes: &mut Taxes) -> Result<()> {
    for (n, r) in c.basket.rows.iter().enumerate() {
        let (Some(l), Some(amount)) = (c.quote.lines.iter().find(|l| l.id == r.line.id), r.amount) else { return Err(changed()) };
        let id = Uuid::now_v7();
        let options: Vec<Value> = r.line.options.iter().map(|o| json!({ "name": o.name.text, "value": o.value.text })).collect();
        sqlx::query!(
            "insert into order_line (id, order_id, sub_order_id, variant_id, product_kind, sku, name, options, qty, unit_price, discount_minor, net_minor, tax_minor,
                gross_minor, weight_g, position)
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
            id,
            order,
            part,
            r.line.variant,
            r.kind,
            r.line.sku,
            r.line.name,
            Value::from(options),
            r.line.qty.0 as Decimal,
            c.rates.price(v, amount, r.class)?.amount() as Decimal,
            l.full.minor().saturating_sub(l.left.minor()),
            l.net.minor(),
            l.tax.minor(),
            l.gross.minor(),
            r.weight_g as Option<Decimal>,
            n as i32
        )
        .execute(&mut *ctx.db)
        .await?;
        taxes.add(c, (Some(id), None), r.class, l.net.minor(), &l.taxes);
    }
    Ok(())
}
async fn charges(ctx: &mut Ctx<'_>, order: Uuid, part: Uuid, c: &Counted, taxes: &mut Taxes) -> Result<()> {
    for (n, x) in c.quote.charges.iter().enumerate() {
        let id = Uuid::now_v7();
        let input = &c.selling.input;
        let class = match x.kind {
            ChargeKind::Shipping => input.shippings.iter().find(|m| m.id == x.id).map(|m| m.tax_class),
            _ => input.extras.iter().find(|m| m.id == x.id).map(|m| m.tax_class),
        };
        let kind = match x.kind {
            ChargeKind::Shipping => "shipping",
            ChargeKind::Handling => "handling",
            ChargeKind::LowOrder => "low_order",
            ChargeKind::Payment => "payment",
            ChargeKind::Other => "other",
        };
        sqlx::query!(
            "insert into order_charge (id, order_id, sub_order_id, kind, name, discount_minor, net_minor, tax_minor, gross_minor, position)
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            id,
            order,
            part,
            kind,
            c.names.get(&x.id).map(|s| s.text.as_str()).unwrap_or_default(),
            x.full.minor().saturating_sub(x.left.minor()),
            x.net.minor(),
            x.tax.minor(),
            x.gross.minor(),
            n as i32
        )
        .execute(&mut *ctx.db)
        .await?;
        taxes.add(c, (None, Some(id)), class.unwrap_or_default(), x.net.minor(), &x.taxes);
    }
    Ok(())
}
impl Taxes {
    fn add(&mut self, c: &Counted, of: (Option<Uuid>, Option<Uuid>), class: Uuid, base: i64, amounts: &[rc_kernel::Money]) {
        for (part, amount) in c.rates.parts(class).iter().zip(amounts) {
            let named = c.rates.named(part.id);
            self.line.push(of.0);
            self.charge.push(of.1);
            self.name.push(named.map(|n| n.name.clone()).unwrap_or_default());
            self.country.push(named.map(|n| n.country.clone()).unwrap_or_default());
            self.percent.push(part.percent);
            self.base.push(base);
            self.amount.push(amount.minor());
        }
    }
}

/// Goods that are counted are promised to this order. The variants are locked already.
pub(super) async fn reserve(ctx: &mut Ctx<'_>, order: Uuid) -> Result<()> {
    let wanted = sqlx::query!(
        "select l.id, l.variant_id, l.qty from order_line l join variant v on v.id = l.variant_id and v.track_stock
         where l.order_id = $1 and l.product_kind = 'physical' order by l.variant_id, l.id",
        order
    )
    .fetch_all(&mut *ctx.db)
    .await?;
    if wanted.is_empty() {
        return Ok(());
    }
    let variants: Vec<Uuid> = wanted.iter().map(|w| w.variant_id).collect();
    let mut places: BTreeMap<Uuid, (Vec<Uuid>, Vec<Shelf>)> = BTreeMap::new();
    let all = sqlx::query!(
        "select l.variant_id, l.location_id, l.on_hand - l.reserved as \"free!\", l.backorder_limit
         from stock_level l join stock_location s on s.id = l.location_id and s.enabled
         where l.variant_id = any($1) order by s.priority desc, s.id",
        &variants
    );
    for l in all.fetch_all(&mut *ctx.db).await? {
        let of = places.entry(l.variant_id).or_default();
        of.0.push(l.location_id);
        of.1.push(Shelf { free: l.free, backorder: l.backorder_limit });
    }
    for w in wanted {
        let (ids, shelves) = places.entry(w.variant_id).or_default();
        for (n, qty) in pick(shelves, w.qty).ok_or_else(changed)? {
            shelves[n].free = shelves[n].free.saturating_sub(qty);
            sqlx::query!(
                "insert into stock_reservation (order_line_id, location_id, variant_id, qty) values ($1, $2, $3, $4)",
                w.id,
                ids[n],
                w.variant_id,
                qty as Decimal
            )
            .execute(&mut *ctx.db)
            .await
            .map_err(|e| if violated(&e) == Some("no_oversell") { changed() } else { e.into() })?;
        }
    }
    Ok(())
}

/// Counts uses of promotions. If somebody has taken the last one a moment ago, the sum is another one now.
async fn redeem(ctx: &mut Ctx<'_>, v: &Visit, order: Uuid, email: &str, c: &Counted) -> Result<()> {
    for (n, a) in c.quote.applied.iter().enumerate() {
        let name = c.basket.promotions.labels.get(&a.promotion).map(|l| v.said(l)).unwrap_or_default();
        sqlx::query!(
            "insert into order_discount (id, order_id, promotion_id, code, label, amount_minor, position) values ($1, $2, $3, $4, $5, $6, $7)",
            Uuid::now_v7(),
            order,
            a.promotion,
            a.code,
            name.text,
            a.amount.minor(),
            n as i32
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    let mut used: Vec<(Uuid, Option<&String>)> = c.quote.applied.iter().map(|a| (a.promotion, a.code.as_ref())).collect();
    used.sort();
    let key = customer_key(email);
    for (promotion, code) in used {
        sqlx::query!(
            "insert into promotion_redemption (order_id, promotion_id, code_id, customer_key)
             values ($1, $2, (select id from promotion_code where promotion_id = $2 and lookup = $3), $4)",
            order,
            promotion,
            code.map(|c| lookup(c)),
            key
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| match violated(&e) {
            Some(c) if c.starts_with("promotion") && !c.ends_with("_fkey") => {
                // Somebody has used it for the last time.
                another_sum()
            }
            _ => e.into(),
        })?;
    }
    Ok(())
}
