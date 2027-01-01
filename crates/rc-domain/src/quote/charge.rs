//! Delivery and other charges on top of goods.

use super::promotion::Refusal;
use super::{Applied, Charge, ChargeKind, Goods, PricedCharge, Refused};
use rc_kernel::{Money, MoneyError};

/// Puts charges next to the goods. A promotion that has waited for the delivery makes it free.
pub fn add_charges(mut goods: Goods, charges: Vec<Charge>) -> Result<Goods, MoneyError> {
    for c in charges {
        // Together with goods in one sum: an amount in another currency is a mistake of whoever calls it.
        Money::zero(goods.rules.currency).checked_add(c.amount)?;
        let mut priced = PricedCharge { id: c.id, kind: c.kind, taxes: c.taxes, full: c.amount, left: c.amount };
        if c.kind == ChargeKind::Shipping {
            for w in std::mem::take(&mut goods.waiting) {
                let why = if !w.methods.is_empty() && !w.methods.contains(&c.id) {
                    Refusal::OtherDelivery
                } else if priced.left.is_zero() {
                    Refusal::NothingLeft
                } else {
                    goods.applied.push(Applied { promotion: w.promotion, code: w.code, amount: priced.left });
                    priced.left = Money::zero(goods.rules.currency);
                    continue;
                };
                goods.refused.push(Refused { promotion: w.promotion, code: w.code, why });
            }
        }
        goods.charges.push(priced);
    }
    Ok(goods)
}
