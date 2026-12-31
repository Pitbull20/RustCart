//! One action for many products. A failure of one does not stop the others.

use super::variants::VariantInput;
use super::write::{self, ProductChanges, each_apart, finish, lock, write};
use super::{Product, price_step};
use crate::access::{Permission, Scope};
use crate::catalog::price::PriceView;
use crate::catalog::{invalid, languages, no_repeats};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_AT_ONCE: usize = 500;

#[derive(Clone, Debug, Deserialize, utoipa::ToSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum BulkAction {
    SetStatus {
        status: String,
    },
    SetBrand {
        /// `null` takes the brand away.
        #[serde(deserialize_with = "Option::deserialize")]
        brand_id: Option<Uuid>,
    },
    AddCategories {
        categories: Vec<Uuid>,
    },
    RemoveCategories {
        categories: Vec<Uuid>,
    },
    AddStores {
        stores: Vec<Uuid>,
    },
    RemoveStores {
        stores: Vec<Uuid>,
    },
    /// Changes base prices in one currency.
    ChangePrices {
        currency: String,
        /// `-10` makes everything ten per cent cheaper.
        percent: String,
        /// `1` rounds to whole hryvnias, `0.01` to kopecks.
        round_to: String,
        /// Shows the present price crossed out next to the new, lower one.
        #[serde(default)]
        cross_out: bool,
    },
    Delete,
}

#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct BulkResult {
    pub changed: usize,
    /// Already were like that.
    pub unchanged: usize,
    pub failed: Vec<BulkFailure>,
}
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct BulkFailure {
    pub id: Uuid,
    /// Empty if there is no such product any more.
    pub title: String,
    pub code: String,
    pub detail: String,
}

pub struct BulkEdit {
    /// Up to 500.
    pub ids: Vec<Uuid>,
    pub action: BulkAction,
}
impl Command for BulkEdit {
    type Output = BulkResult;
    const NAME: &'static str = "product.bulk";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<BulkResult> {
        no_repeats("ids", &self.ids)?;
        if self.ids.is_empty() || self.ids.len() > MAX_AT_ONCE {
            return Err(invalid("too_many", "ids", format!("1 to {MAX_AT_ONCE} products at once")));
        }
        let formula = Formula::of(&self.action)?;
        let l = languages(&mut *ctx.db).await?;
        let mut result = BulkResult { changed: 0, unchanged: 0, failed: vec![] };
        let products = lock(ctx, &self.ids).await?;
        for id in self.ids.iter().filter(|id| !products.iter().any(|p| p.id == **id)) {
            result.failed.push(BulkFailure { id: *id, title: String::new(), code: "not_found".into(), detail: "product not found".into() });
        }
        let mut written = Vec::new();
        for p in products {
            let done = each_apart(ctx, async |ctx| match &self.action {
                BulkAction::Delete => write::delete(ctx, &p).await.map(|()| false),
                a => write(ctx, &l, &p, &changes(a, formula.as_ref(), &p)?).await.map(|()| true),
            })
            .await?;
            match done {
                Ok(true) => written.push(p),
                Ok(false) => result.changed += 1,
                Err(e) => result.failed.push(BulkFailure { id: p.id, title: String::new(), code: e.code().into(), detail: e.to_string() }),
            }
        }
        let failed: Vec<Uuid> = result.failed.iter().map(|f| f.id).collect();
        for p in sqlx::query!("select id, title from product where id = any($1)", &failed).fetch_all(&mut *ctx.db).await? {
            result.failed.iter_mut().filter(|f| f.id == p.id).for_each(|f| f.title.clone_from(&p.title));
        }
        for o in finish(ctx, &l, &written, &[]).await? {
            if o == write::Outcome::Unchanged { result.unchanged += 1 } else { result.changed += 1 }
        }
        Ok(result)
    }
}

/// A checked formula for prices.
struct Formula {
    currency: String,
    factor: Decimal,
    step: Decimal,
    cross_out: bool,
}
impl Formula {
    fn of(a: &BulkAction) -> Result<Option<Self>> {
        let BulkAction::ChangePrices { currency, percent, round_to, cross_out } = a else { return Ok(None) };
        let percent: Decimal = percent.trim().parse().map_err(|_| invalid("bad_number", "percent", "for example -10 or 5.5"))?;
        if percent <= Decimal::from(-100) || percent > Decimal::from(1000) || percent.scale() > 4 {
            return Err(invalid("bad_number", "percent", "more than -100, up to 1000"));
        }
        Ok(Some(Formula {
            currency: currency.clone(),
            factor: Decimal::ONE + percent / Decimal::ONE_HUNDRED,
            step: price_step("round_to", round_to)?,
            cross_out: *cross_out,
        }))
    }
    fn apply(&self, p: &PriceView) -> Result<PriceView> {
        let parse = |s: &str| s.parse::<Decimal>().map_err(AppError::internal);
        let old = parse(&p.amount)?;
        let steps = (old * self.factor / self.step).round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        let new = (steps * self.step).normalize();
        // Ten per cent off 4.40 rounded to tens is nothing, and off 6.00 it is 10.00.
        let backwards = (self.factor < Decimal::ONE && new > old) || (self.factor > Decimal::ONE && new < old);
        if backwards || (new.is_zero() && !old.is_zero()) {
            return Err(AppError::invalid("rounding_is_too_coarse", "round_to", format!("{old} would become {new}")));
        }
        let crossed = if self.cross_out && new < old {
            Some(old.normalize().to_string())
        } else {
            // An old price that is not higher any more would only make people laugh.
            p.compare_at.clone().filter(|c| parse(c).is_ok_and(|c| c > new))
        };
        Ok(PriceView { amount: new.to_string(), compare_at: crossed })
    }
}

fn changes(a: &BulkAction, formula: Option<&Formula>, p: &Product) -> Result<ProductChanges> {
    let with = |have: &[Uuid], more: &[Uuid]| {
        let mut all = have.to_vec();
        all.extend(more.iter().filter(|m| !have.contains(m)));
        Some(all)
    };
    let without = |have: &[Uuid], less: &[Uuid]| Some(have.iter().copied().filter(|h| !less.contains(h)).collect());
    let none = ProductChanges::default();
    Ok(match a {
        BulkAction::SetStatus { status } => ProductChanges { status: Some(status.clone()), ..none },
        BulkAction::SetBrand { brand_id } => ProductChanges { brand_id: Some(*brand_id), ..none },
        BulkAction::AddCategories { categories } => ProductChanges { categories: with(&p.categories, categories), ..none },
        BulkAction::RemoveCategories { categories } => ProductChanges { categories: without(&p.categories, categories), ..none },
        BulkAction::AddStores { stores } => ProductChanges { stores: with(&p.stores, stores), ..none },
        BulkAction::RemoveStores { stores } => ProductChanges { stores: without(&p.stores, stores), ..none },
        BulkAction::ChangePrices { .. } => {
            let Some(f) = formula else { return Ok(none) };
            let mut variants: Vec<VariantInput> = p.variants.iter().cloned().map(Into::into).collect();
            for v in &mut variants {
                if let Some(price) = v.prices.get_mut(&f.currency) {
                    *price = f.apply(price)?;
                }
            }
            ProductChanges { variants: Some(variants), ..none }
        }
        BulkAction::Delete => none,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_follow_the_formula() {
        let f = |percent: &str, round: &str, cross_out| {
            Formula::of(&BulkAction::ChangePrices { currency: "UAH".into(), percent: percent.into(), round_to: round.into(), cross_out })
                .unwrap()
                .unwrap()
        };
        let price = |a: &str, c: Option<&str>| PriceView { amount: a.into(), compare_at: c.map(Into::into) };
        assert_eq!(f("-10", "0.01", false).apply(&price("149.90", None)).unwrap(), price("134.91", None));
        assert_eq!(f("-10", "1", true).apply(&price("149.90", None)).unwrap(), price("135", Some("149.9")));
        assert_eq!(f("5.5", "0.5", true).apply(&price("100", Some("104"))).unwrap(), price("105.5", None), "the old price is lower now");
        assert_eq!(f("0", "0.01", false).apply(&price("10", Some("12"))).unwrap(), price("10", Some("12")));
        for (percent, round, cheap) in [("-10", "10", "4.40"), ("-10", "10", "6"), ("5", "100", "120"), ("0", "10", "4")] {
            assert!(f(percent, round, false).apply(&price(cheap, None)).is_err(), "{cheap} {percent}% by {round}");
        }
        assert_eq!(f("-10", "10", false).apply(&price("0", None)).unwrap(), price("0", None), "free stays free");
        for bad in ["-100", "x", "1001"] {
            let a = BulkAction::ChangePrices { currency: "UAH".into(), percent: bad.into(), round_to: "1".into(), cross_out: false };
            assert!(Formula::of(&a).is_err(), "{bad}");
        }
    }
}
