//! Taxes and the sum.

use super::{Goods, Quote, QuotedCharge, QuotedLine, Rules, TaxBy, TaxPart, TaxSum, part, sum, weight};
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

/// Goods and charges are the same to a tax: an amount and its rates.
type Part<'a> = (Money, &'a [TaxPart]);

/// The tax of every part.
fn taxes(rules: Rules, parts: &[Part]) -> Result<Vec<Money>, MoneyError> {
    let percents = parts.iter().map(|p| percent(p.1)).collect::<Result<Vec<_>, _>>()?;
    if rules.tax_by == TaxBy::Line {
        return parts.iter().zip(percents).map(|(l, p)| tax_of(l.0, p, rules)).collect();
    }
    let mut out = vec![Money::zero(rules.currency); parts.len()];
    let mut groups: Vec<Decimal> = percents.clone();
    groups.sort();
    groups.dedup();
    for p in groups {
        let of_it: Vec<usize> = (0..parts.len()).filter(|n| percents[*n] == p).collect();
        let left: Vec<Money> = of_it.iter().map(|n| parts[*n].0).collect();
        let tax = tax_of(sum(rules.currency, left.iter().copied())?, p, rules)?;
        let shares = tax.allocate(&left.iter().map(|m| weight(*m)).collect::<Vec<_>>());
        for (n, share) in of_it.into_iter().zip(shares) {
            out[n] = share;
        }
    }
    Ok(out)
}

/// What one part has come to.
struct Taxed {
    net: Money,
    tax: Money,
    gross: Money,
    taxes: Vec<Money>,
}

pub fn tax_and_total(goods: Goods) -> Result<Quote, MoneyError> {
    let Goods { rules, lines, charges, applied, refused, waiting } = goods;
    let currency = rules.currency;
    let mut sums: Vec<TaxSum> = Vec::new();
    let parts: Vec<Part> = lines.iter().map(|l| (l.left, &l.taxes[..])).chain(charges.iter().map(|c| (c.left, &c.taxes[..]))).collect();
    let mut all = Vec::with_capacity(parts.len());
    for (tax, (left, rates)) in taxes(rules, &parts)?.into_iter().zip(&parts) {
        let (net, gross) = match rules.shown {
            Tax::Included => (left.checked_sub(tax)?, *left),
            Tax::Excluded => (*left, left.checked_add(tax)?),
        };
        // Several taxes on one line share what they make together: 2 cents of 5 % and 7 % are one cent each.
        let shares = tax.allocate(&rates.iter().map(|t| share(t.percent)).collect::<Vec<_>>());
        for (t, amount) in rates.iter().zip(&shares) {
            match sums.iter_mut().find(|s| s.id == t.id && s.percent == t.percent) {
                Some(s) => (s.base, s.amount) = (s.base.checked_add(net)?, s.amount.checked_add(*amount)?),
                None => sums.push(TaxSum { id: t.id, percent: t.percent, base: net, amount: *amount }),
            }
        }
        all.push(Taxed { net, tax, gross, taxes: shares });
    }
    sums.sort_by(|a, b| b.percent.cmp(&a.percent).then(a.id.cmp(&b.id)));
    let total = |f: fn(&Taxed) -> Money| sum(currency, all.iter().map(f));
    let (net, tax, gross) = (total(|t| t.net)?, total(|t| t.tax)?, total(|t| t.gross)?);
    let mut all = all.into_iter();
    let lines = lines.into_iter().zip(all.by_ref()).map(|(l, t)| QuotedLine {
        id: l.id,
        full: l.full,
        discounts: l.discounts,
        left: l.left,
        net: t.net,
        tax: t.tax,
        gross: t.gross,
        taxes: t.taxes,
    });
    let lines: Vec<QuotedLine> = lines.collect();
    let charges = charges.into_iter().zip(all).map(|(c, t)| QuotedCharge {
        id: c.id,
        kind: c.kind,
        full: c.full,
        left: c.left,
        net: t.net,
        tax: t.tax,
        gross: t.gross,
        taxes: t.taxes,
    });
    Ok(Quote {
        full: sum(currency, lines.iter().map(|l| l.full))?,
        discount: sum(currency, applied.iter().map(|a| a.amount))?,
        net,
        tax,
        gross,
        taxes: sums,
        charges: charges.collect(),
        lines,
        applied,
        refused,
        waiting,
    })
}
/// Percents have up to six decimal places.
fn share(percent: Decimal) -> u64 {
    use rust_decimal::prelude::ToPrimitive;
    percent.checked_mul(Decimal::from(1_000_000)).and_then(|p| p.to_u64()).unwrap_or(0)
}
