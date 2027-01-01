//! An order as its customer sees it: on a page that only they have a link to, and in letters.

use super::Address;
use crate::access::{Permission, Scope};
use crate::catalog::{Labels, read_labels};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use crate::storefront::{Amount, Price, Said};
use crate::worker::Lease;
use jiff::SignedDuration;
use rc_db::Time;
use rc_kernel::{Currency, Money, UnitPrice};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

const PURPOSE: &str = "order-page";
/// A provider gets this one, to send the customer back. It is not for strangers to know who has ordered and where they live.
const BACK: &str = "order-back";
/// For so long the page tells who has ordered and where it goes. Links get into other hands, and later nobody needs it.
/// Steps that customers see, and that themes have words for. What a newer version writes is left out.
const STEPS: &[&str] = &["placed", "paid", "shipped", "cancelled", "note", "authorized", "processing", "refunded", "revived"];
/// Of these, the ones that are not marked as visible: the version before payments by card had no words for them, and somebody
/// may go back to it.
const MONEY_STEPS: &[&str] = &["authorized", "processing", "refunded", "revived"];
const PERSONAL: SignedDuration = SignedDuration::from_hours(24 * 60);

/// Who has the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Customer,
    /// Somebody who came from the provider. Most often it is the customer too, but nobody can be sure.
    Passer,
}
/// The last part of the address of the page. Nobody can make it up, and nothing about it is kept.
pub fn link(app: &App, order: Uuid) -> String {
    signed(app, order, PURPOSE)
}
pub fn back_link(app: &App, order: Uuid) -> String {
    signed(app, order, BACK)
}
fn signed(app: &App, order: Uuid, purpose: &str) -> String {
    format!("{}{}", order.simple(), hex::encode(app.keys.sign(purpose, &order.to_string())))
}
pub fn open(app: &App, token: &str) -> Option<(Uuid, Holder)> {
    let (id, signature) = token.split_at_checked(32)?;
    let (id, signature) = (Uuid::try_parse(id).ok()?, hex::decode(signature).ok()?);
    let of = |purpose| app.keys.verify(purpose, &id.to_string(), &signature);
    let holder = if of(PURPOSE) { Holder::Customer } else { of(BACK).then_some(Holder::Passer)? };
    Some((id, holder))
}

#[derive(Debug, Serialize)]
pub struct OrderShown {
    pub id: Uuid,
    /// Letters go there however long ago it was.
    #[serde(skip)]
    pub email: String,
    pub store: Uuid,
    pub number: String,
    /// `2027-01-31`, where the store is.
    pub placed_on: String,
    /// The language that it has been made in. Names of goods are in it.
    pub locale: String,
    /// `open`, `completed` or `cancelled`.
    pub state: String,
    pub payment_status: String,
    pub fulfillment_status: String,
    pub lines: Vec<LineShown>,
    pub discounts: Vec<NamedSum>,
    /// Delivery and other charges, before a promotion that has made the delivery free.
    pub charges: Vec<NamedSum>,
    pub full: Price,
    pub total: Price,
    /// `true`: taxes are in the prices. `null`: there are none.
    pub tax_included: Option<bool>,
    pub taxes: Vec<NamedSum>,
    pub shipping: Option<String>,
    /// For a pickup: where to come.
    pub shipping_note: Option<Said>,
    pub payment: Option<String>,
    /// It is paid at once, and that is still to be done: the page has a button.
    pub to_pay: bool,
    /// Nobody has paid yet, so the customer can still go back to the cart.
    pub waiting: bool,
    /// No real money.
    pub test: bool,
    /// What has gone back to the customer.
    pub refunded: Option<Price>,
    /// It is cancelled, and the money has not gone back yet.
    pub to_return: Option<Price>,
    /// What to do to pay. Only while there is something to pay.
    pub instructions: Option<Said>,
    /// What is left to pay.
    pub due: Option<Price>,
    pub due_on: Option<String>,
    /// `15:40`, if it is today.
    pub due_at: Option<String>,
    /// `null` a long time after the order.
    pub person: Option<Person>,
    pub shipments: Vec<ShipmentShown>,
    /// What has happened, the first thing first.
    pub steps: Vec<StepShown>,
}
#[derive(Debug, Serialize)]
pub struct Person {
    pub email: String,
    pub phone: String,
    pub address: Address,
    pub comment: String,
}
#[derive(Debug, Serialize)]
pub struct LineShown {
    pub name: String,
    pub sku: String,
    pub options: Vec<OptionShown>,
    pub qty: Amount,
    /// Of one.
    pub price: Price,
    pub full: Price,
    pub total: Price,
    pub picture: Option<Uuid>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct OptionShown {
    pub name: String,
    pub value: String,
}
#[derive(Debug, Serialize)]
pub struct NamedSum {
    pub name: String,
    pub amount: Price,
}
#[derive(Debug, Serialize)]
pub struct ShipmentShown {
    pub id: Uuid,
    pub carrier: String,
    pub tracking_no: String,
    pub tracking_url: String,
    pub sent_on: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct StepShown {
    pub id: Uuid,
    /// `placed`, `paid`, `authorized`, `processing`, `refunded`, `revived`, `shipped`, `cancelled` or `note`. Letters to the owner
    /// are about other things too, see [`happened`].
    pub kind: String,
    pub on: String,
    pub message: String,
    /// It has been cancelled because nobody has paid in time.
    pub late: bool,
    /// It has been cancelled because the customer has changed their mind before paying.
    pub changed: bool,
    pub amount: Option<Price>,
}

/// `locale` is the language of whoever looks; the owner's texts are given in it, if they are written in it.
pub async fn shown(app: &App, order: Uuid, locale: Option<&str>) -> Result<OrderShown> {
    let mut db = app.db.acquire().await?;
    let o = sqlx::query!(
        "select o.id, o.number, o.store_id, o.state, o.payment_status, o.fulfillment_status, o.email, o.phone, o.address, o.comment, o.prices_include_tax,
                o.total_minor, o.shipping_note, o.locale as \"lang: String\", c.code as \"money!: String\", c.exponent, s.default_locale as \"main: String\",
                to_char(o.placed_at at time zone s.timezone, 'YYYY-MM-DD') as \"placed_on!\", to_char(o.payment_due_at at time zone s.timezone, 'YYYY-MM-DD') as due_on,
                o.placed_at as \"placed: Time\", s.timezone, o.awaits_money,
                case when o.payment_due_at < $2::timestamptz + interval '1 day' then to_char(o.payment_due_at at time zone s.timezone, 'HH24:MI') end as due_at,
                exists (select from payment x where x.order_id = o.id and x.test) as \"test!\",
                coalesce((select x.module_id not in ('core.cod', 'core.invoice') from payment x where x.order_id = o.id order by x.created_at desc, x.id desc limit 1), false) as \"by_module!\",
                (select coalesce(sum(refunded_minor), 0)::bigint from payment x where x.order_id = o.id) as \"back!\",
                (select instructions from payment x where x.order_id = o.id order by created_at, id limit 1) as instructions,
                (select name from order_charge x where x.order_id = o.id and x.kind = 'shipping' limit 1) as shipping,
                (select name from payment x where x.order_id = o.id order by created_at, id limit 1) as payment,
                (select coalesce(sum(captured_minor - refunded_minor - charged_back_minor), 0)::bigint from payment x where x.order_id = o.id) as \"got!\"
         from sales_order o join store s on s.id = o.store_id join currency c on c.code = o.currency
         where o.id = $1",
        order,
        app.now() as _
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(AppError::NotFound("order"))?;
    let currency = Currency::new(&o.money, o.exponent as u8).map_err(AppError::internal)?;
    let price = |minor: i64| Price::paid(Money::new(minor, currency));
    // As the customer has seen it: with the tax inside or without it.
    let as_seen = |net: i64, gross: i64| if o.prices_include_tax { gross } else { net };
    let speaks = locale.unwrap_or(&o.lang);
    let pick = |all: Option<serde_json::Value>| -> Option<Said> {
        let all: Labels = read_labels(all?);
        let best = [speaks, &o.lang, &o.main].into_iter().find_map(|l| all.get_key_value(l)).or_else(|| all.iter().next());
        best.map(|(l, text)| Said { text: text.clone(), lang: (l != speaks).then(|| l.clone()) })
    };

    let lines = sqlx::query!(
        "select l.name, l.sku, l.options, l.qty, l.unit_price, l.discount_minor, l.net_minor, l.gross_minor,
                (select m.media_id from product_media m join media f on f.id = m.media_id and f.kind = 'image' left join variant_media w on w.variant_id = v.id and w.media_id = m.media_id
                 where m.product_id = v.product_id order by w.media_id is null, m.position, m.media_id limit 1) as picture
         from order_line l join variant v on v.id = l.variant_id where l.order_id = $1 order by l.position, l.id",
        order
    )
    .fetch_all(&mut *db)
    .await?;
    let mut full = 0_i64;
    let mut line = Vec::with_capacity(lines.len());
    for l in lines {
        let left = as_seen(l.net_minor, l.gross_minor);
        let whole = left.saturating_add(l.discount_minor);
        full = full.saturating_add(whole);
        line.push(LineShown {
            name: l.name,
            sku: l.sku,
            options: serde_json::from_value(l.options)?,
            qty: Amount(l.qty),
            price: UnitPrice::new(l.unit_price, currency).map_err(AppError::internal)?.into(),
            full: price(whole)?,
            total: price(left)?,
            picture: l.picture,
        });
    }
    let named = |all: Vec<(String, i64)>| -> Result<Vec<NamedSum>> {
        all.into_iter().map(|(name, minor)| Ok(NamedSum { name, amount: price(minor)? })).collect()
    };
    let charges = sqlx::query!(
        "select name, discount_minor, net_minor, gross_minor from order_charge where order_id = $1 order by position, id",
        order
    )
    .fetch_all(&mut *db)
    .await?;
    let charges = charges.into_iter().map(|c| (c.name, as_seen(c.net_minor, c.gross_minor).saturating_add(c.discount_minor))).collect();
    let discounts = sqlx::query!("select label, code, amount_minor from order_discount where order_id = $1 order by position, id", order)
        .fetch_all(&mut *db)
        .await?;
    let taxes = sqlx::query!(
        "select name, sum(amount_minor)::bigint as \"amount!\" from order_tax where order_id = $1 group by name, percent having sum(amount_minor) > 0 order by percent desc, name",
        order
    )
    .fetch_all(&mut *db)
    .await?;
    let shipments = sqlx::query_as!(
        ShipmentShown,
        "select s.id, s.carrier, s.tracking_no, s.tracking_url, to_char(s.shipped_at at time zone $2, 'YYYY-MM-DD') as sent_on
         from shipment s join sub_order p on p.id = s.sub_order_id where p.order_id = $1 and s.state not in ('draft', 'cancelled') order by s.id",
        order,
        o.timezone
    )
    .fetch_all(&mut *db)
    .await?;
    let steps = sqlx::query!(
        "select id, kind, message, data, to_char(at at time zone $2, 'YYYY-MM-DD') as \"on!\" from order_event
         where order_id = $1 and kind = any($3) and (customer_visible or kind = any($4)) order by at, id limit 200",
        order,
        o.timezone,
        STEPS as _,
        MONEY_STEPS as _
    )
    .fetch_all(&mut *db)
    .await?;
    let left = o.total_minor.saturating_sub(o.got).max(0);
    let owes = o.state == "open" && left > 0;
    Ok(OrderShown {
        id: o.id,
        email: o.email.clone(),
        store: o.store_id,
        number: o.number,
        placed_on: o.placed_on,
        lines: line,
        discounts: named(discounts.into_iter().map(|d| (d.label, d.amount_minor)).collect())?,
        charges: named(charges)?,
        full: price(full)?,
        total: price(o.total_minor)?,
        tax_included: (!taxes.is_empty()).then_some(o.prices_include_tax),
        taxes: named(taxes.into_iter().map(|t| (t.name, t.amount)).collect())?,
        shipping: o.shipping,
        shipping_note: pick(Some(o.shipping_note)),
        payment: o.payment,
        to_pay: owes && o.by_module && o.payment_status == "unpaid",
        waiting: o.awaits_money && o.state == "open" && o.payment_status == "unpaid",
        test: o.test,
        refunded: (o.back > 0).then(|| price(o.back)).transpose()?,
        to_return: (o.state == "cancelled" && o.got > 0).then(|| price(o.got)).transpose()?,
        due_at: o.due_at.filter(|_| owes),
        instructions: if owes { pick(o.instructions) } else { None },
        due: owes.then(|| price(left)).transpose()?,
        due_on: o.due_on.filter(|_| owes),
        person: if app.now() - o.placed < PERSONAL {
            Some(Person { email: o.email, phone: o.phone, address: serde_json::from_value(o.address)?, comment: o.comment })
        } else {
            None
        },
        shipments,
        steps: steps
            .into_iter()
            .map(|e| {
                Ok(StepShown {
                    id: e.id,
                    late: e.data["late"] == true,
                    changed: e.data["changed"] == true,
                    amount: e.data["amount_minor"].as_i64().filter(|m| *m > 0).map(price).transpose()?,
                    kind: e.kind,
                    on: e.on,
                    message: e.message,
                })
            })
            .collect::<Result<_>>()?,
        locale: o.lang,
        state: o.state,
        payment_status: o.payment_status,
        fulfillment_status: o.fulfillment_status,
    })
}

/// One thing that has happened, for a letter about it: to the owner also about what customers do not see.
pub async fn happened(app: &App, event: Uuid) -> Result<StepShown> {
    let e = sqlx::query!(
        "select e.id, e.kind, e.message, e.data, to_char(e.at at time zone s.timezone, 'YYYY-MM-DD') as \"on!\", c.code as \"money!: String\", c.exponent
         from order_event e join sales_order o on o.id = e.order_id join store s on s.id = o.store_id join currency c on c.code = o.currency where e.id = $1",
        event
    )
    .fetch_optional(&app.db)
    .await?
    .ok_or(AppError::NotFound("event"))?;
    let currency = Currency::new(&e.money, e.exponent as u8).map_err(AppError::internal)?;
    Ok(StepShown {
        id: e.id,
        late: false,
        changed: false,
        amount: e.data["amount_minor"].as_i64().filter(|m| *m > 0).map(|m| Price::paid(Money::new(m, currency))).transpose()?,
        kind: e.kind,
        on: e.on,
        message: e.message,
    })
}
/// The language that an order has been made in.
pub async fn locale_of(app: &App, order: Uuid) -> Result<String> {
    let locale = sqlx::query_scalar!("select locale as \"l!: String\" from sales_order where id = $1", order);
    locale.fetch_optional(&app.db).await?.ok_or(AppError::NotFound("order"))
}
impl OrderShown {
    /// Without what only the customer may know.
    pub fn for_a_passer(mut self) -> Self {
        (self.person, self.shipping_note) = (None, None);
        self.shipments.clear();
        self.steps.iter_mut().for_each(|s| s.message.clear());
        self.steps.retain(|s| s.kind != "note");
        self.waiting = false;
        self
    }
}

/// Writes into the history that a letter has gone, or why it has not. Together with the job, so it is written once.
pub struct LetterSent {
    pub order: Uuid,
    pub letter: super::Letter,
    /// `None`: nobody has written yet how to send letters.
    pub to: Option<String>,
    /// What the mail server has said, if it did not take it.
    pub trouble: Option<String>,
}
impl Command for LetterSent {
    type Output = ();
    const NAME: &'static str = "order.letter";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let kind = match (&self.to, &self.trouble) {
            (_, Some(_)) => "letter_refused",
            (Some(_), None) => "letter",
            (None, None) => "no_letter",
        };
        let message: String = self.trouble.iter().flat_map(|t| t.chars()).filter(|c| !c.is_control()).take(500).collect();
        let data = json!({ "letter": self.letter, "to": self.to });
        super::record(ctx, self.order, super::Step { kind, customer_visible: false, message: &message, data }).await?;
        Ok(())
    }
}
/// Each of several people gets a letter of their own: an address that does not exist is no reason to leave out the others.
pub struct SplitLetter {
    pub order: Uuid,
    pub letter: super::Letter,
    /// What it is about.
    pub event: Option<Uuid>,
    pub to: Vec<String>,
}
impl Command for SplitLetter {
    type Output = ();
    const NAME: &'static str = "order.split_letter";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        for to in &self.to {
            let task = json!({ "order": self.order, "letter": self.letter, "event": self.event, "to": to });
            ctx.enqueue(super::letter_job(task)).await?;
        }
        Ok(())
    }
}
/// See [`App::execute_leased`].
pub async fn letter_sent(app: &App, lease: &Lease, sent: LetterSent) -> Result<()> {
    app.execute_leased(&crate::worker::who(lease), &sent, lease).await
}
