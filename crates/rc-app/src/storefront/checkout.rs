//! The checkout: where to send it, how to pay, and what it all comes to.
//!
//! Everything that has been typed is kept next to the cart, so the page works without scripts: a form is sent, the
//! page is shown again with what is in it now.

use super::basket::{Basket, Rates, Sums};
use super::cart::{CartCode, CartLine, typed};
use super::price::Price;
use super::{Said, Tree, Visit};
use crate::access::{Permission, Scope};
use crate::auth::{normalize_email, token_hash};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use crate::order::payment::Offers;
use crate::promotion::customer_key;
use crate::selling::{self, PaymentMethod, Selling, ShippingKind, ShippingMethod};
use jiff::SignedDuration;
use rc_domain::address::{self, Asked};
use rc_domain::quote::terms::{Chosen, Parcel, Target};
use rc_domain::quote::{self, Charge, ChargeKind, Quote};
use rc_kernel::{Money, Rounding};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

pub const PATH: &str = "checkout";
/// What has been typed is personal, and the computer may be somebody else's.
pub const KEPT: SignedDuration = SignedDuration::from_hours(24);

/// As it has been typed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    pub email: String,
    pub name: String,
    pub phone: String,
    pub company: String,
    pub tax_number: String,
    pub country: String,
    pub region: String,
    pub city: String,
    pub postcode: String,
    pub line1: String,
    pub line2: String,
    /// The number of a post office. It is not a street, and whoever goes back to a courier finds their street again.
    pub branch: String,
    pub shipping: Option<Uuid>,
    pub payment: Option<Uuid>,
    pub comment: String,
    pub terms: bool,
}
impl Form {
    /// Without what nobody types: endless texts, and signs that would break a letter into two.
    pub fn tidy(mut self) -> Self {
        let line = |s: &mut String| {
            *s = s.split(|c: char| c.is_control() || c.is_whitespace()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            *s = s.chars().take(200).collect();
        };
        for s in [&mut self.email, &mut self.name, &mut self.phone, &mut self.company, &mut self.tax_number, &mut self.region] {
            line(s);
        }
        for s in [&mut self.city, &mut self.postcode, &mut self.line1, &mut self.line2, &mut self.branch] {
            line(s);
        }
        // A dash is how people say that they have none.
        if !self.postcode.contains(char::is_alphanumeric) {
            self.postcode.clear();
        }
        self.country = self.country.to_uppercase().chars().filter(char::is_ascii_uppercase).take(2).collect();
        self.comment = self.comment.replace("\r\n", "\n").chars().filter(|c| *c == '\n' || !c.is_control()).take(1000).collect();
        self.comment = self.comment.trim().into();
        self
    }
}

/// An address that letters can be sent to. Without this an order would be made, and nobody would hear of it.
pub(crate) fn mailbox(text: &str) -> Option<String> {
    normalize_email(text).ok().filter(|e| rc_infra::mail::good_address(e))
}

#[derive(Debug, Serialize)]
pub struct CheckoutPage {
    pub lines: Vec<CartLine>,
    pub codes: Vec<CartCode>,
    #[serde(flatten)]
    pub sums: Sums,
    pub form: Form,
    /// What the form asks for.
    pub asks: Asks,
    /// Two letters. Their names are added by whoever shows the page.
    #[serde(skip)]
    pub countries: Vec<String>,
    /// Empty if there is nothing to deliver, or if it does not go there, see `delivery`.
    pub shippings: Vec<Offer>,
    /// Empty if there is nothing to pay.
    pub payments: Vec<Offer>,
    /// There are things in the cart that have to be brought.
    pub delivery: bool,
    /// What everybody who buys has to agree with.
    pub terms: Option<Terms>,
    /// What is wrong, by the names of fields.
    pub problems: BTreeMap<&'static str, &'static str>,
    /// A fingerprint of the sums that are on the page. It comes back with the order: nobody pays what they have not seen.
    pub seen: String,
    pub items: i64,
    #[serde(skip)]
    pub tree: Tree,
}
/// `needed`, `optional` or `no`.
#[derive(Debug, Serialize)]
pub struct Asks {
    pub phone: &'static str,
    /// `address`, `branch`, or `none` if the customer comes or there is nothing to bring.
    pub place: &'static str,
    pub region: &'static str,
    pub postcode: &'static str,
    /// What it costs, or whether it goes there at all, depends on the postcode: ask for it next to the country.
    pub postcode_first: bool,
}
#[derive(Debug, Serialize)]
pub struct Offer {
    pub id: Uuid,
    pub kind: &'static str,
    pub label: Said,
    pub note: Said,
    /// Only of a way of delivery.
    pub price: Option<Price>,
    pub chosen: bool,
}
#[derive(Debug, Serialize)]
pub struct Terms {
    pub label: String,
    pub url: String,
}

/// Everything about one order that can be known before it is made.
pub(crate) struct Counted {
    pub basket: Basket,
    pub selling: Selling,
    pub rates: Rates,
    pub quote: Quote,
    /// Names of charges.
    pub names: BTreeMap<Uuid, Said>,
    /// As it has been typed, with what has been chosen for the customer.
    pub form: Form,
    pub countries: Vec<String>,
    /// Some of the goods have to be brought.
    pub delivery: bool,
    /// Ways of delivery for this basket whose price, or whether they go there at all, depends on the postcode.
    by_postcode: Vec<Uuid>,
    terms: Option<Terms>,
    shippings: Vec<(Uuid, Price)>,
    payments: Vec<Uuid>,
}
impl Counted {
    pub fn shipping(&self) -> Option<&ShippingMethod> {
        self.selling.input.shippings.iter().find(|m| Some(m.id) == self.form.shipping)
    }
    pub fn payment(&self) -> Option<&PaymentMethod> {
        self.selling.input.payments.iter().find(|m| Some(m.id) == self.form.payment)
    }
    /// How it is paid, if there is anything to pay.
    pub fn pays(&self) -> Option<&PaymentMethod> {
        self.payment().filter(|_| !self.quote.gross.is_zero())
    }
    /// Where a courier goes, if anybody goes.
    pub fn place(&self) -> Option<ShippingKind> {
        self.shipping().map(|m| m.kind).filter(|k| *k != ShippingKind::Pickup)
    }
    pub fn asks(&self) -> Asks {
        let key = |a: Asked| match a {
            Asked::Needed => "needed",
            Asked::Optional => "optional",
            Asked::No => "no",
        };
        let country = &self.form.country;
        let (region, postcode) = match self.place() {
            Some(ShippingKind::Address) => (address::region(country), address::postcode(country)),
            // The number of a post office says enough.
            Some(_) => (if address::region(country) == Asked::Needed { Asked::Needed } else { Asked::Optional }, Asked::No),
            None => (Asked::No, Asked::No),
        };
        let first = !self.by_postcode.is_empty();
        let postcode = match self.form.shipping {
            Some(way) if self.by_postcode.contains(&way) => Asked::Needed,
            None if first => Asked::Needed,
            // Whoever has chosen something else may still want to see what the others cost.
            _ if first && postcode == Asked::No => Asked::Optional,
            _ => postcode,
        };
        Asks {
            phone: match self.selling.input.ask_phone.as_str() {
                "no" => "no",
                "optional" => "optional",
                _ => "needed",
            },
            place: self.place().map_or("none", ShippingKind::key),
            region: key(region),
            postcode: key(postcode),
            postcode_first: first,
        }
    }
    /// What keeps it from becoming an order, by the names of fields.
    pub fn problems(&self) -> BTreeMap<&'static str, &'static str> {
        let (f, asks) = (&self.form, self.asks());
        let mut out = BTreeMap::new();
        let mut need = |name: &'static str, value: &str, how: &str| {
            if how == "needed" && value.is_empty() {
                out.insert(name, "required");
            }
        };
        need("name", &f.name, "needed");
        need("email", &f.email, "needed");
        need("phone", &f.phone, asks.phone);
        if asks.place != "none" {
            need("city", &f.city, "needed");
        }
        match asks.place {
            "address" => need("line1", &f.line1, "needed"),
            "branch" => need("branch", &f.branch, "needed"),
            _ => {}
        }
        need("region", &f.region, asks.region);
        need("postcode", &f.postcode, asks.postcode);
        if !f.email.is_empty() && mailbox(&f.email).is_none() {
            out.insert("email", "bad_email");
        }
        if asks.phone != "no" && !f.phone.is_empty() && !address::good_phone(&f.phone) {
            out.insert("phone", "bad_phone");
        }
        if self.delivery && self.shippings.is_empty() {
            out.insert("shipping", if !self.by_postcode.is_empty() && f.postcode.is_empty() { "needs_postcode" } else { "no_delivery" });
        }
        if !self.quote.gross.is_zero() && self.payments.is_empty() {
            out.insert("payment", "no_payment");
        }
        if self.terms.is_some() && !f.terms {
            out.insert("terms", "terms_needed");
        }
        out
    }
    /// The same sums and the same goods give the same text.
    pub fn seen(&self) -> String {
        let q = &self.quote;
        let lines: Vec<_> = self.basket.rows.iter().zip(&q.lines).map(|(r, l)| (r.line.variant, r.line.qty, l.left.minor())).collect();
        let charges: Vec<_> = q.charges.iter().map(|c| (c.id, c.left.minor())).collect();
        let f = &self.form;
        let all = serde_json::json!([q.gross.currency().code(), q.gross.minor(), q.tax.minor(), lines, charges, f.payment, f.country]);
        hex::encode(&Sha256::digest(all.to_string())[..12])
    }
}

/// Counts an order that is made of this cart and this form.
pub(crate) async fn count(
    db: &mut PgConnection,
    v: &Visit,
    selling: Selling,
    cart: Uuid,
    codes: &[String],
    mut form: Form,
    offers: &Offers,
) -> Result<Counted> {
    let customer = mailbox(&form.email).map(|e| customer_key(&e));
    let basket = Basket::read(db, v, cart, codes, customer.as_deref()).await?;
    let delivery = basket.rows.iter().any(|r| r.kind == "physical");

    let countries = countries(db, &selling, delivery).await?;
    if !countries.contains(&form.country) {
        let own = v.front.country.iter().find(|c| countries.contains(c));
        form.country = own.or(countries.first()).cloned().unwrap_or_default();
    }
    let home = Rates::load(db, v, None).await?;
    // Most customers live in the same country as the store.
    let abroad = Some(&form.country).filter(|c| !c.is_empty() && v.front.country.as_ref() != Some(c));
    let there = match abroad {
        Some(c) => Rates::load(db, v, Some(c)).await?,
        None => home.clone(),
    };

    // Whoever comes for it pays the tax of the place where they come.
    let (here, away) = (basket.goods(v, &home)?, basket.goods(v, &there)?);
    let ways: &[ShippingMethod] = if delivery { &selling.input.shippings } else { &[] };
    let to = Target { country: &form.country, postcode: &form.postcode };
    let at_home = Target { country: v.front.country.as_deref().unwrap_or_default(), postcode: "" };
    let mut by_postcode = Vec::new();
    let mut shippings: Vec<(Uuid, Money, Price)> = Vec::new();
    for m in ways {
        let (goods, rates, to) = if m.kind == ShippingKind::Pickup { (&here, &home, at_home) } else { (&away, &there, to) };
        let parcel = parcel(&basket, goods.left().map_err(AppError::internal)?);
        if !m.when.fits(parcel.total, to, Chosen::default()).map_err(AppError::internal)? {
            continue;
        }
        if m.kind != ShippingKind::Pickup && m.tariff.by_postcode(&parcel, &form.country) {
            by_postcode.push(m.id);
        }
        if let Some(amount) = m.tariff.price(&parcel, to).map_err(AppError::internal)? {
            let money = rates.once(v, amount, m.tax_class)?;
            shippings.push((m.id, money, v.money(money)?));
        }
    }
    let way = shippings.iter().find(|s| Some(s.0) == form.shipping).or(shippings.first());
    form.shipping = way.map(|w| w.0);
    let pickup = ways.iter().any(|m| Some(m.id) == form.shipping && m.kind == ShippingKind::Pickup);
    let (mut goods, rates, to) = if pickup { (here, home, at_home) } else { (away, there, to) };
    let total = goods.left().map_err(AppError::internal)?;

    let mut names = BTreeMap::new();
    if let Some((id, amount, _)) = way
        && let Some(m) = ways.iter().find(|m| m.id == *id)
    {
        names.insert(*id, v.pick(&m.label));
        let charge = Charge { id: *id, kind: ChargeKind::Shipping, amount: *amount, taxes: rates.parts(m.tax_class) };
        goods = quote::add_charges(goods, vec![charge]).map_err(AppError::internal)?;
    }
    let brought = goods.charges.iter().map(|c| c.left);
    let base = Money::sum(v.currency, brought.chain([total])).map_err(AppError::internal)?;
    let mut payments: Vec<Uuid> = Vec::new();
    for m in &selling.input.payments {
        let fits = m.when.fits(total, to, Chosen { shipping: form.shipping, payment: None }).map_err(AppError::internal)?;
        if fits && offers.take(m, base) {
            payments.push(m.id);
        }
    }
    let extras = |payment: Option<Uuid>, names: &mut BTreeMap<Uuid, Said>| -> Result<Vec<Charge>> {
        let mut out = Vec::new();
        for e in &selling.input.extras {
            let chosen = Chosen { shipping: form.shipping, payment };
            if !e.rule.when.fits(total, to, chosen).map_err(AppError::internal)? {
                continue;
            }
            let Some((fixed, share)) = e.rule.price(base, v.currency, Rounding::HalfUp).map_err(AppError::internal)? else { continue };
            let amount = rates.once(v, fixed, e.tax_class)?.checked_add(share).map_err(AppError::internal)?;
            if !amount.is_zero() {
                names.insert(e.id, v.pick(&e.label));
                out.push(Charge { id: e.id, kind: e.rule.kind, amount, taxes: rates.parts(e.tax_class) });
            }
        }
        Ok(out)
    };
    // What costs nothing is not paid for, and a charge for the way to pay must not change that.
    if base.is_zero() && extras(None, &mut BTreeMap::new())?.is_empty() {
        payments.clear();
    }
    form.payment = payments.iter().find(|p| Some(**p) == form.payment).or(payments.first()).copied();
    let more = extras(form.payment, &mut names)?;
    let quote = quote::add_charges(goods, more).and_then(quote::tax_and_total).map_err(AppError::internal)?;
    let shippings = shippings.into_iter().map(|s| (s.0, s.2)).collect();
    let terms = match selling.input.terms_page {
        Some(page) => terms(db, v, page).await?,
        None => None,
    };
    Ok(Counted { basket, selling, rates, quote, names, form, countries, delivery, by_postcode, terms, shippings, payments })
}
fn parcel(basket: &Basket, total: Money) -> Parcel {
    let (mut weight, mut items) = (Decimal::ZERO, Decimal::ZERO);
    for r in basket.rows.iter().filter(|r| r.kind == "physical" && r.amount.is_some()) {
        let qty = r.line.qty.0;
        weight = weight.saturating_add(r.weight_g.unwrap_or_default().saturating_mul(qty));
        // What is weighed is one thing.
        items = items.saturating_add(if qty.is_integer() { qty } else { Decimal::ONE });
    }
    Parcel { total, weight: weight.checked_div(Decimal::ONE_THOUSAND).unwrap_or_default(), items }
}
/// Where the store delivers. If nothing has to be brought, customers live anywhere.
async fn countries(db: &mut PgConnection, selling: &Selling, delivery: bool) -> Result<Vec<String>> {
    let mut named = Vec::new();
    let couriers = || selling.input.shippings.iter().filter(|m| m.kind != ShippingKind::Pickup);
    for m in couriers() {
        match m.tariff.countries() {
            Some(all) if m.when.countries.is_empty() => named.extend(all.into_iter().map(str::to_string)),
            Some(all) => named.extend(all.into_iter().filter(|c| m.when.countries.iter().any(|x| x == c)).map(str::to_string)),
            None if !m.when.countries.is_empty() => named.extend(m.when.countries.clone()),
            None => {
                named.clear();
                break;
            }
        }
    }
    let anywhere = !delivery || (named.is_empty() && couriers().next().is_some());
    if delivery && couriers().next().is_none() {
        return Ok(vec![]);
    }
    let all = sqlx::query_scalar!(
        "select code as \"c!: String\" from country where enabled and ($1 or code::text = any($2)) order by code",
        anywhere,
        &named
    );
    Ok(all.fetch_all(db).await?)
}

/// What a token leads to.
#[derive(Debug)]
pub enum Checkout {
    Page(Box<CheckoutPage>),
    /// It has become an order already.
    Ordered(Uuid),
    /// Nothing to order, or something in it cannot be bought: the cart tells what.
    NotReady,
}
/// `check`: somebody has tried to order, so the page has to say what is wrong.
pub async fn checkout(app: &App, v: &Visit, token: Option<&str>, check: bool, offers: &Offers) -> Result<Checkout> {
    let mut db = app.db.acquire().await?;
    let Some(token) = token else { return Ok(Checkout::NotReady) };
    let found = sqlx::query!(
        "select c.id, c.codes, c.order_id, k.form as \"form?\",
                (select least(coalesce(sum(case when qty = trunc(qty) then qty else 1 end), 0), 9999)::bigint from cart_line l where l.cart_id = c.id) as \"items!\"
         from cart c left join checkout k on k.cart_id = c.id and k.updated_at > $3
         where c.token_hash = $1 and c.store_id = $2",
        &token_hash(token)[..],
        v.front.id,
        (v.now - KEPT) as _
    );
    let Some(cart) = found.fetch_optional(&mut *db).await? else { return Ok(Checkout::NotReady) };
    if let Some(order) = cart.order_id {
        return Ok(Checkout::Ordered(order));
    }
    // What another version has written may not fit, and then the customer types it again.
    let form = cart.form.and_then(|f| serde_json::from_value(f).ok()).unwrap_or_default();
    let selling = selling::load(&mut db, v.front.id, true).await?;
    let c = count(&mut db, v, selling, cart.id, &cart.codes, form, offers).await?;
    if !c.basket.ready() {
        return Ok(Checkout::NotReady);
    }
    let (asks, seen, problems) = (c.asks(), c.seen(), if check { c.problems() } else { no_way(&c) });
    let offer = |m: &ShippingMethod, price: &Price| Offer {
        id: m.id,
        kind: m.kind.key(),
        label: v.pick(&m.label),
        note: v.pick(&m.note),
        price: Some(*price),
        chosen: Some(m.id) == c.form.shipping,
    };
    let ways = &c.selling.input;
    let shippings = c.shippings.iter().filter_map(|(id, price)| Some(offer(ways.shippings.iter().find(|m| m.id == *id)?, price)));
    let pay = |m: &PaymentMethod| Offer {
        id: m.id,
        kind: m.kind.key(),
        label: v.pick(&m.label),
        note: v.pick(&m.note),
        price: None,
        chosen: Some(m.id) == c.form.payment,
    };
    let (shippings, payments) =
        (shippings.collect(), ways.payments.iter().filter(|m| c.payments.contains(&m.id)).map(pay).collect::<Vec<_>>());
    Ok(Checkout::Page(Box::new(CheckoutPage {
        codes: cart.codes.into_iter().map(|code| typed(v, code, &c.basket.promotions, &c.quote)).collect::<Result<_>>()?,
        sums: Sums::new(v, &c.basket.promotions, &c.rates, &c.names, &c.quote)?,
        shippings,
        payments,
        lines: c.basket.lines(v, &c.rates, &c.quote)?,
        form: c.form,
        countries: c.countries,
        delivery: c.delivery,
        asks,
        terms: c.terms,
        problems,
        seen,
        items: cart.items,
        tree: Tree::load(&mut db, v, &[]).await?,
    })))
}
/// What no form can correct is told at once, and not after everything has been typed.
fn no_way(c: &Counted) -> BTreeMap<&'static str, &'static str> {
    c.problems().into_iter().filter(|p| ["no_delivery", "no_payment"].contains(&p.1)).collect()
}
/// A page that nobody can read is not asked about: a draft must not stop the shop.
async fn terms(db: &mut PgConnection, v: &Visit, page: Uuid) -> Result<Option<Terms>> {
    let found = sqlx::query!(
        "select t.title, a.path from content_entry e join content_store s on s.entry_id = e.id and s.store_id = $2
         cross join lateral (select title from content_translation x where x.entry_id = e.id order by locale <> $3::text, locale <> $4::text, locale limit 1) t
         cross join lateral (select path from url_canonical x where x.entity_id = e.id and x.store_id = $2 order by locale <> $3::text, locale <> $4::text, locale limit 1) a
         where e.id = $1 and e.status = 'published'",
        page,
        v.front.id,
        v.locale,
        v.default_locale()
    );
    Ok(found.fetch_optional(db).await?.map(|t| Terms { label: t.title, url: v.link(&t.path) }))
}

/// What has been typed so far. A page that does not ask for the address any more must not make the shop forget it.
pub async fn typed_before(app: &App, store: Uuid, token: &str) -> Result<Form> {
    let form = sqlx::query_scalar!(
        "select k.form from checkout k join cart c on c.id = k.cart_id where c.token_hash = $1 and c.store_id = $2 and k.updated_at > $3",
        &token_hash(token)[..],
        store,
        (app.now() - KEPT) as _
    );
    Ok(form.fetch_optional(&app.db).await?.and_then(|f| serde_json::from_value(f).ok()).unwrap_or_default())
}
/// Keeps what has been typed. Whether it is right is asked when somebody orders.
pub struct SaveForm {
    pub store: Uuid,
    pub token: String,
    pub form: Form,
}
impl Command for SaveForm {
    type Output = ();
    const NAME: &'static str = "checkout.save";
    const PERMISSION: Permission = Permission::Anyone;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query!(
            "insert into checkout (cart_id, form, updated_at) select id, $3, $4 from cart where token_hash = $1 and store_id = $2 and order_id is null
             on conflict (cart_id) do update set form = excluded.form, updated_at = excluded.updated_at",
            &token_hash(&self.token)[..],
            self.store,
            serde_json::to_value(self.form.clone().tidy())?,
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
        Ok(())
    }
}
pub(crate) async fn forget_old(ctx: &mut Ctx<'_>) -> Result<()> {
    sqlx::query!("delete from checkout where updated_at < $1", (ctx.now - KEPT) as _).execute(&mut *ctx.db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_is_tidied() {
        let f = Form {
            name: "  Олена\r\nBcc: everybody@example.com \u{0} ".into(),
            city: "x".repeat(500),
            country: " ua".into(),
            comment: " one\r\ntwo\u{7} ".into(),
            ..Default::default()
        };
        let f = f.tidy();
        assert_eq!((f.name.as_str(), f.city.len(), f.country.as_str()), ("Олена Bcc: everybody@example.com", 200, "UA"));
        assert_eq!(f.comment, "one\ntwo");
    }
}
