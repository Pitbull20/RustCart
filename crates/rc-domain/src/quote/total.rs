//! Taxes and the sum.

use super::{Goods, PricedLine, Quote, QuotedLine, Rules, TaxBy, TaxPart, TaxSum, part, sum, weight};
use crate::tax::Tax;
use rc_kernel::{Money, MoneyError};
use rust_decimal::Decimal;

/// The tax on an amount, which has it inside or does not.
fn tax_of(amount: Money, percent: Decimal, rules: Rules) -> Result<Money, MoneyError> {
    let whole = match rules.shown {
        Tax::Included => Decimal::ONE_HUNDRED.checked_add(percent).ok_or(MoneyError::Overflow)?,
        Tax::Excluded => Decimal::ONE_HUNDRED,
    };
    part(amount, percent, whole, rules.rounding)
}
fn percent(taxes: &[TaxPart]) -> Result<Decimal, MoneyError> {
    taxes.iter().try_fold(Decimal::ZERO, |a, t| a.checked_add(t.percent)).ok_or(MoneyError::Overflow)
}

/// The tax of every line.
fn taxes(rules: Rules, lines: &[PricedLine]) -> Result<Vec<Money>, MoneyError> {
    let percents = lines.iter().map(|l| percent(&l.taxes)).collect::<Result<Vec<_>, _>>()?;
    if rules.tax_by == TaxBy::Line {
        return lines.iter().zip(percents).map(|(l, p)| tax_of(l.left, p, rules)).collect();
    }
    let mut out = vec![Money::zero(rules.currency); lines.len()];
    let mut groups: Vec<Decimal> = percents.clone();
    groups.sort();
    groups.dedup();
    for p in groups {
        let of_it: Vec<usize> = (0..lines.len()).filter(|n| percents[*n] == p).collect();
        let left: Vec<Money> = of_it.iter().map(|n| lines[*n].left).collect();
        let tax = tax_of(sum(rules.currency, left.iter().copied())?, p, rules)?;
        let shares = tax.allocate(&left.iter().map(|m| weight(*m)).collect::<Vec<_>>());
        for (n, share) in of_it.into_iter().zip(shares) {
            out[n] = share;
        }
    }
    Ok(out)
}

pub fn tax_and_total(goods: Goods) -> Result<Quote, MoneyError> {
    let Goods { rules, lines, applied, refused } = goods;
    let currency = rules.currency;
    let mut sums: Vec<TaxSum> = Vec::new();
    let mut out = Vec::with_capacity(lines.len());
    for (tax, l) in taxes(rules, &lines)?.into_iter().zip(lines) {
        let (net, gross) = match rules.shown {
            Tax::Included => (l.left.checked_sub(tax)?, l.left),
            Tax::Excluded => (l.left, l.left.checked_add(tax)?),
        };
        // Several taxes on one line share what they make together: 2 cents of 5 % and 7 % are one cent each.
        let parts = tax.allocate(&l.taxes.iter().map(|t| share(t.percent)).collect::<Vec<_>>());
        for (t, amount) in l.taxes.iter().zip(&parts) {
            match sums.iter_mut().find(|s| s.id == t.id && s.percent == t.percent) {
                Some(s) => (s.base, s.amount) = (s.base.checked_add(net)?, s.amount.checked_add(*amount)?),
                None => sums.push(TaxSum { id: t.id, percent: t.percent, base: net, amount: *amount }),
            }
        }
        out.push(QuotedLine { id: l.id, full: l.full, discounts: l.discounts, left: l.left, net, tax, gross, taxes: parts });
    }
    sums.sort_by(|a, b| b.percent.cmp(&a.percent).then(a.id.cmp(&b.id)));
    Ok(Quote {
        full: sum(currency, out.iter().map(|l| l.full))?,
        discount: sum(currency, applied.iter().map(|a| a.amount))?,
        net: sum(currency, out.iter().map(|l| l.net))?,
        tax: sum(currency, out.iter().map(|l| l.tax))?,
        gross: sum(currency, out.iter().map(|l| l.gross))?,
        taxes: sums,
        lines: out,
        applied,
        refused,
    })
}
/// Percents have up to six decimal places.
fn share(percent: Decimal) -> u64 {
    use rust_decimal::prelude::ToPrimitive;
    percent.checked_mul(Decimal::from(1_000_000)).and_then(|p| p.to_u64()).unwrap_or(0)
}
