//! The customer goes to pay, or goes back to the cart instead.

use super::{At, Start};
use crate::access::{Permission, Scope};
use crate::auth::{throttle, token_hash};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use crate::order::act::cancel;
use crate::order::lock;
use jiff::SignedDuration;
use rc_db::Time;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

/// Where the customer goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Nowhere,
    Go(String),
    /// A form that the browser sends: the address and the fields.
    Form(String, Vec<(String, String)>),
}

/// Whoever begins to pay gets at least so much time. Whoever comes back to a page that is open gets what is left of it. Providers do not open a page for less than half an hour.
const AT_LEAST: SignedDuration = SignedDuration::from_mins(45);
/// So long a request may be on its way, and that is longer than a module may think. Pressed twice, the button asks for the same page; later, nobody knows the address of
/// that page, so nobody can pay there, and a new payment is the clean way out: some providers remember their mistakes, and
/// would give the same one to the same key for a day.
const ON_ITS_WAY: SignedDuration = SignedDuration::from_secs(20);
/// Providers count their time from when the payment was made.
const FRESH: SignedDuration = SignedDuration::from_mins(10);
/// For so long after the order anybody may still begin to pay. Otherwise goods could be held for ever.
const LAST: SignedDuration = SignedDuration::from_hours(24);
const MOST: i64 = 20;

pub(super) struct BeginPayment<'a> {
    pub order: Uuid,
    pub back: &'a str,
    /// The address of the shop, for messages of the provider.
    pub site: &'a str,
}
pub(super) enum Begun {
    /// They have been sent there already, and that page still waits for them.
    Again(Step),
    Start {
        provider: String,
        at: At,
        start: Start,
    },
}
impl Command for BeginPayment<'_> {
    type Output = Begun;
    const NAME: &'static str = "payment.begin";
    // Whoever has the link to the order.
    const PERMISSION: Permission = Permission::Anyone;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Begun> {
        throttle::payments(&mut *ctx.db, self.order, ctx.now).await?;
        let o = lock(ctx, self.order, Self::PERMISSION, None).await?;
        let nothing = || AppError::conflict("nothing_to_pay", "there is nothing to pay");
        if o.state != "open" || o.payment_status != "unpaid" {
            return Err(nothing());
        }
        let p = sqlx::query!(
            "select p.id, p.module_id, p.method, p.closed, p.step, p.state, p.amount_minor, p.currency as \"currency: String\", p.expires_at as \"expires_at: Time\",
                    p.created_at as \"created_at: Time\", p.begun_at as \"begun_at: Time\",
                    o.payment_due_at as \"due: Time\", o.placed_at as \"placed_at: Time\", o.locale as \"locale: String\", s.name as shop,
                    (select count(*) from payment x where x.order_id = o.id) as \"attempts!\"
             from payment p join sales_order o on o.id = p.order_id join store s on s.id = o.store_id
             where p.order_id = $1 and p.module_id not in ('core.cod', 'core.invoice') order by p.created_at desc, p.id desc limit 1",
            o.id
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or_else(nothing)?;
        let open = !p.closed && ["created", "action_required"].contains(&p.state.as_str());
        let left = p.expires_at.map(|t| t - ctx.now);
        let sent = p.step.is_some();
        if let Some(step) = p.step.filter(|_| open && left.is_some_and(|l| l > SignedDuration::from_mins(2))) {
            return Ok(Begun::Again(serde_json::from_value(step)?));
        }
        let mut payment = p.id;
        let on_its_way = !sent && p.begun_at.is_some_and(|t| ctx.now < t + ON_ITS_WAY);
        let never_begun = p.expires_at.is_none() && ctx.now < p.created_at + FRESH;
        let mut expires_at = p.expires_at.filter(|_| open && on_its_way);
        let again = expires_at.is_some();
        if !again {
            if ctx.now > p.due.unwrap_or(p.placed_at).max(p.placed_at + LAST) {
                return Err(AppError::conflict("too_late", "the order is too old to begin to pay for it"));
            }
            let until = p.due.unwrap_or(ctx.now).max(ctx.now + AT_LEAST);
            expires_at = Some(until);
            sqlx::query!("update sales_order set payment_due_at = $2 where id = $1", o.id, until as _).execute(&mut *ctx.db).await?;
            if !(open && never_begun) {
                if p.attempts >= MOST {
                    return Err(AppError::conflict("too_many_attempts", "enough"));
                }
                payment = Uuid::now_v7();
                // Nobody has got the address of its page.
                sqlx::query!(
                    "update payment set state = 'failed', closed = true, check_at = null where id = $1 and state = 'created'",
                    p.id
                )
                .execute(&mut *ctx.db)
                .await?;
                sqlx::query!(
                    "insert into payment (id, order_id, module_id, method, name, instructions, currency, amount_minor, created_at)
                     select $2, order_id, module_id, method, name, instructions, currency, amount_minor, $3 from payment where id = $1",
                    p.id,
                    payment,
                    ctx.now as _
                )
                .execute(&mut *ctx.db)
                .await?;
            }
        }
        let expires_at = expires_at.unwrap_or(ctx.now + AT_LEAST);
        // If the process dies now, somebody will ask what has become of it.
        sqlx::query!(
            "update payment set expires_at = $2, check_at = $3, checks = 1, asked_at = $4, begun_at = case when $5 then begun_at else $4 end
             where id = $1",
            payment,
            expires_at as _,
            (ctx.now + SignedDuration::from_mins(2)) as _,
            ctx.now as _,
            again
        )
        .execute(&mut *ctx.db)
        .await?;
        let start = Start {
            payment,
            method: p.method,
            minor: p.amount_minor,
            title: format!("№ {}, {}", o.number, p.shop),
            expires_at,
            back: self.back.into(),
            hook: format!("{}hooks/{}/{}", self.site, p.module_id, o.store),
            key: payment.to_string(),
        };
        Ok(Begun::Start { provider: p.module_id, at: At { store: o.store, locale: p.locale, currency: p.currency }, start })
    }
}

/// Where the customer has to go now.
#[derive(Clone, Debug, PartialEq)]
pub struct Next {
    pub provider: String,
    pub step: Step,
}
/// `None` if they have to go nowhere.
pub async fn next_step(app: &App, order: Uuid) -> Result<Option<Next>> {
    let next = sqlx::query!(
        "select p.module_id, p.step as \"step!\" from payment p join sales_order o on o.id = p.order_id
         where o.id = $1 and o.state = 'open' and o.payment_status = 'unpaid' and p.state in ('created', 'action_required') and not p.closed
           and p.step is not null and p.expires_at > $2
         order by p.created_at desc, p.id desc limit 1",
        order,
        app.now() as _
    );
    let next = next.fetch_optional(&app.db).await?;
    let next = next.and_then(|n| Some(Next { provider: n.module_id, step: serde_json::from_value(n.step).ok()? }));
    Ok(next.filter(|n| n.step != Step::Nowhere))
}

/// The order that a cart has become.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OfCart {
    pub order: Uuid,
    /// It is not paid yet, and everything can still be changed.
    pub waiting: bool,
}
pub async fn of_cart(app: &App, store: Uuid, token: &str) -> Result<Option<OfCart>> {
    let found = sqlx::query_as!(
        OfCart,
        "select o.id as order, o.awaits_money and o.state = 'open' as \"waiting!\" from cart c join sales_order o on o.id = c.order_id
         where c.token_hash = $1 and c.store_id = $2",
        &token_hash(token)[..],
        store
    );
    Ok(found.fetch_optional(&app.db).await?)
}

/// The customer wants to buy something else, or to pay in another way: the order goes, and the cart is there again.
pub struct ChangeOrder {
    pub store: Uuid,
    pub order: Uuid,
    /// Of the cart.
    pub token: String,
}
impl Command for ChangeOrder {
    type Output = ();
    const NAME: &'static str = "order.change";
    const PERMISSION: Permission = Permission::Anyone;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let cart = sqlx::query_scalar!(
            "select id from cart where token_hash = $1 and store_id = $2 and order_id = $3 for update",
            &token_hash(&self.token)[..],
            self.store,
            self.order
        );
        // It has been done in another tab.
        let Some(cart) = cart.fetch_optional(&mut *ctx.db).await? else { return Ok(()) };
        let o = lock(ctx, self.order, Self::PERMISSION, None).await?;
        if o.state == "open" {
            if !o.awaits_money || o.payment_status != "unpaid" {
                return Err(AppError::conflict("already_paid", "it has been paid already"));
            }
            cancel(ctx, &o, "", json!({ "changed": true }), false).await?;
        }
        sqlx::query!("update cart set order_id = null, version = version + 1, updated_at = $2 where id = $1", cart, ctx.now as _)
            .execute(&mut *ctx.db)
            .await?;
        Ok(())
    }
}
