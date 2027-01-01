//! The cart. It belongs to whoever has its token: a cart is not an account, and there is nothing in it but goods.
//!
//! What it costs is never kept: prices are counted anew every time it is looked at, see `storefront::cart`.

use crate::access::{Permission, Scope, Who};
use crate::auth::{new_token, throttle, token_hash};
use crate::catalog::invalid;
use crate::error::{AppError, Result, violated};
use crate::exec::{App, Command, Ctx};
use crate::promotion;
use jiff::SignedDuration;
use rc_domain::quantity::Limits;
use rust_decimal::Decimal;
use sqlx::PgConnection;
use uuid::Uuid;

/// Nobody buys more different things at once.
pub const MOST_LINES: usize = 200;
const MOST_CODES: usize = 5;
/// How long an abandoned one waits for its owner.
pub const KEPT: SignedDuration = SignedDuration::from_hours(24 * 90);

/// Where the customer is standing.
#[derive(Clone, Debug)]
pub struct Place {
    pub store: Uuid,
    pub locale: String,
    pub currency: String,
}
/// What a change has led to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    /// For a new cart.
    pub token: Option<String>,
    /// How many things there are now, to be written next to the cart. What is weighed is one thing.
    pub items: i64,
    /// There were fewer than asked for.
    pub fewer: bool,
}

pub struct AddToCart {
    pub place: Place,
    pub token: Option<String>,
    pub variant: Uuid,
    pub qty: Decimal,
}
impl Command for AddToCart {
    type Output = Changed;
    const NAME: &'static str = "cart.add";
    const PERMISSION: Permission = Permission::Anyone;
    // Everybody who walks in leaves a trace here, and nobody will ever read it.
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Changed> {
        let limits = limits(ctx, &self.place, self.variant).await?;
        // A token that nobody has given is not accepted: somebody else may know it too.
        let there = match &self.token {
            Some(t) => lock(ctx, self.place.store, t).await?,
            None => None,
        };
        let (cart, token) = match there {
            Some(id) => (id, None),
            None => {
                throttle::carts(&mut *ctx.db, ctx.who, ctx.now).await?;
                let (id, token) = (Uuid::now_v7(), new_token());
                sqlx::query!(
                    "insert into cart (id, store_id, token_hash, currency, locale, created_at, updated_at) values ($1, $2, $3, $4, $5, $6, $6)",
                    id,
                    self.place.store,
                    &token_hash(&token)[..],
                    &self.place.currency as _,
                    &self.place.locale as _,
                    ctx.now as _
                )
                .execute(&mut *ctx.db)
                .await?;
                (id, Some(token))
            }
        };
        let print = self.variant.as_bytes().to_vec();
        let was = sqlx::query_scalar!("select qty from cart_line where cart_id = $1 and fingerprint = $2", cart, &print)
            .fetch_optional(&mut *ctx.db)
            .await?;
        let wanted = was.unwrap_or_default().saturating_add(self.qty.max(Decimal::ZERO));
        let qty = limits.fit(wanted).ok_or_else(|| AppError::conflict("out_of_stock", "there is nothing left"))?;
        if was.is_none() {
            let lines =
                sqlx::query_scalar!("select count(*) as \"n!\" from cart_line where cart_id = $1", cart).fetch_one(&mut *ctx.db).await?;
            if lines as usize >= MOST_LINES {
                return Err(AppError::conflict("cart_is_full", format!("up to {MOST_LINES} different things")));
            }
        }
        sqlx::query!(
            "insert into cart_line (id, cart_id, variant_id, qty, fingerprint) values ($1, $2, $3, $4, $5)
             on conflict (cart_id, fingerprint) do update set qty = excluded.qty",
            Uuid::now_v7(),
            cart,
            self.variant,
            qty as Decimal,
            &print
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| match violated(&e) {
            // It has been deleted a moment ago.
            Some("cart_line_variant_id_fkey") => AppError::NotFound("product"),
            _ => e.into(),
        })?;
        let items = touch(ctx, cart, Some(&self.place)).await?;
        Ok(Changed { token, items, fewer: qty < wanted })
    }
}

/// Zero takes the line away.
pub struct SetQuantity {
    pub place: Place,
    pub token: String,
    pub line: Uuid,
    pub qty: Decimal,
}
impl Command for SetQuantity {
    type Output = Changed;
    const NAME: &'static str = "cart.set";
    const PERMISSION: Permission = Permission::Anyone;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Changed> {
        let Some(cart) = lock(ctx, self.place.store, &self.token).await? else { return Ok(Changed::default()) };
        let line = sqlx::query!("select variant_id, qty from cart_line where id = $1 and cart_id = $2", self.line, cart);
        // It has been taken away in another tab, which is what most people want from it anyway.
        let Some(line) = line.fetch_optional(&mut *ctx.db).await? else {
            return Ok(Changed { items: touch(ctx, cart, None).await?, ..Default::default() });
        };
        let mut fewer = false;
        if self.qty <= Decimal::ZERO {
            sqlx::query!("delete from cart_line where id = $1", self.line).execute(&mut *ctx.db).await?;
        } else {
            let qty = match limits(ctx, &self.place, line.variant_id).await {
                Ok(l) => l.fit(self.qty),
                // What is not sold any more can only be taken away.
                Err(AppError::NotFound(_)) => None,
                Err(e) => return Err(e),
            };
            fewer = qty.is_none_or(|q| q < self.qty);
            if let Some(qty) = qty {
                sqlx::query!("update cart_line set qty = $2 where id = $1", self.line, qty as Decimal).execute(&mut *ctx.db).await?;
            }
        }
        Ok(Changed { items: touch(ctx, cart, Some(&self.place)).await?, fewer, token: None })
    }
}

/// Adds a code, or takes it away. Whether it gives anything in this cart is seen in the cart itself.
pub struct UseCode {
    pub place: Place,
    pub token: String,
    pub code: String,
    pub on: bool,
}
impl Command for UseCode {
    type Output = ();
    const NAME: &'static str = "cart.code";
    const PERMISSION: Permission = Permission::Anyone;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        // Nobody has made a code that is too long or has strange signs in it.
        let unknown = || invalid("unknown_code", "code", "there is no such code");
        let code = crate::catalog::text("code", &self.code, 100).map_err(|_| unknown())?;
        let Some(cart) = lock(ctx, self.place.store, &self.token).await? else { return Ok(()) };
        let mut codes = sqlx::query_scalar!("select codes from cart where id = $1", cart).fetch_one(&mut *ctx.db).await?;
        codes.retain(|c| promotion::lookup(c) != promotion::lookup(&code));
        if self.on {
            let found = promotion::find(&mut *ctx.db, self.place.store, std::slice::from_ref(&code), None, ctx.now).await?;
            if let Some((_, why)) = found.troubles.first() {
                use promotion::CodeTrouble::*;
                return Err(match why {
                    Unknown => unknown(),
                    NotYet => invalid("code_not_yet", "code", "it does not work yet"),
                    Over => invalid("code_is_over", "code", "it does not work any more"),
                    UsedUp => invalid("code_used_up", "code", "it has been used up"),
                });
            }
            if codes.len() >= MOST_CODES {
                return Err(AppError::conflict("too_many_codes", format!("up to {MOST_CODES} codes")));
            }
            codes.push(code);
        }
        sqlx::query!("update cart set codes = $2 where id = $1", cart, &codes).execute(&mut *ctx.db).await?;
        touch(ctx, cart, Some(&self.place)).await?;
        Ok(())
    }
}
/// Codes are short, so nobody may try them one after another for long.
pub async fn use_code(app: &App, who: &Who, command: &UseCode) -> Result<()> {
    if !command.on {
        return app.execute(who, command).await;
    }
    let limit = [throttle::codes(who)];
    throttle::attempt(app, &limit).await?;
    let done = app.execute(who, command).await;
    if !matches!(&done, Err(e) if e.code() == "unknown_code") {
        throttle::succeeded(&mut *app.db.acquire().await?, &limit).await?;
    }
    done
}

/// Carts that nobody has touched for a long time.
pub(crate) async fn forget_old(ctx: &mut Ctx<'_>) -> Result<()> {
    sqlx::query!("delete from cart where updated_at < $1", (ctx.now - KEPT) as _).execute(&mut *ctx.db).await?;
    Ok(())
}

/// The cart of this token. Whoever changes it in another tab waits. One that has become an order is not changed any more.
pub(crate) async fn lock(ctx: &mut Ctx<'_>, store: Uuid, token: &str) -> Result<Option<Uuid>> {
    let id = sqlx::query_scalar!(
        "select id from cart where token_hash = $1 and store_id = $2 and order_id is null for update",
        &token_hash(token)[..],
        store
    );
    Ok(id.fetch_optional(&mut *ctx.db).await?)
}
async fn touch(ctx: &mut Ctx<'_>, cart: Uuid, place: Option<&Place>) -> Result<i64> {
    sqlx::query!(
        "update cart set version = version + 1, updated_at = $2, currency = coalesce($3::text, currency::text), locale = coalesce($4::text, locale::text) where id = $1",
        cart,
        ctx.now as _,
        place.map(|p| p.currency.as_str()),
        place.map(|p| p.locale.as_str())
    )
    .execute(&mut *ctx.db)
    .await?;
    items(&mut *ctx.db, cart).await
}
pub(crate) async fn items(db: &mut PgConnection, cart: Uuid) -> Result<i64> {
    let n = sqlx::query_scalar!(
        "select least(coalesce(sum(case when qty = trunc(qty) then qty else 1 end), 0), 9999)::bigint as \"n!\" from cart_line where cart_id = $1",
        cart
    );
    Ok(n.fetch_one(db).await?)
}
/// How many can be bought. `NotFound` if it is not on sale here.
async fn limits(ctx: &mut Ctx<'_>, place: &Place, variant: Uuid) -> Result<Limits> {
    let r = sqlx::query!(
        "select p.min_qty, p.qty_step, p.max_qty, s.available + s.backorder as \"left?\"
         from variant v join product p on p.id = v.product_id and p.status = 'active'
         join product_store o on o.product_id = p.id and o.store_id = $2 and o.available_from <= $4 and (o.available_until is null or o.available_until > $4)
         join price_list l on l.kind = 'base' and l.currency::text = $3 join price r on r.variant_id = v.id and r.price_list_id = l.id and r.min_qty = 1
         left join lateral variant_stock(v.id) s on true
         where v.id = $1 and v.status = 'active'",
        variant,
        place.store,
        place.currency,
        ctx.now as _
    )
    .fetch_optional(&mut *ctx.db)
    .await?
    .ok_or(AppError::NotFound("product"))?;
    Ok(Limits { min: r.min_qty, step: r.qty_step, max: r.max_qty, left: r.left })
}
