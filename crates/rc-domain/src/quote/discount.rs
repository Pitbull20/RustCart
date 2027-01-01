//! Prices of lines and everything that makes them lower.

use super::promotion::{Conditions, Effect, Promotion, Refusal, amount};
use super::{Applied, FreeDelivery, Goods, Line, PricedLine, Refused, Rules, least, part, sum, weight};
use rc_kernel::{Money, MoneyError, UnitPrice};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use uuid::Uuid;

/// What a promotion takes off every line, or why it takes nothing.
type Cut = Result<Vec<Money>, Refusal>;

/// One of a group: what it gives alone, and then who is asked first if several give the same. The best is the last.
type Rival = (i64, i32, Reverse<Uuid>, usize);

struct Counter<'a> {
    rules: Rules,
    lines: &'a [Line],
    promotions: &'a [Promotion],
    full: Vec<Money>,
    total: Money,
}

pub fn price_goods(rules: Rules, lines: &[Line], promotions: &[Promotion]) -> Result<Goods, MoneyError> {
    let full = lines.iter().map(|l| l.unit.extend(l.qty, rules.rounding)).collect::<Result<Vec<_>, _>>()?;
    let c = Counter { rules, lines, promotions, total: sum(rules.currency, full.iter().copied())?, full };
    let refuse = |n: usize, why| Refused { promotion: promotions[n].id, code: promotions[n].code.clone(), why };

    // Each alone first: what cannot work at all is left out, and of a group the best one is found.
    let (mut single, mut refused, mut waiting) = (Vec::new(), Vec::new(), Vec::new());
    let mut groups: BTreeMap<&str, Vec<Rival>> = BTreeMap::new();
    for (n, p) in promotions.iter().enumerate() {
        if let Effect::FreeDelivery { methods } = &p.effect {
            match c.trouble(&p.conditions)? {
                Some(why) => refused.push(refuse(n, why)),
                None => {
                    waiting.push((Reverse(p.priority), FreeDelivery { promotion: p.id, code: p.code.clone(), methods: methods.clone() }))
                }
            }
            continue;
        }
        match (c.cut(p, &c.full)?, p.exclusive_group.as_deref()) {
            (Err(why), _) => refused.push(refuse(n, why)),
            (Ok(_), None) => single.push(n),
            (Ok(cut), Some(g)) => groups.entry(g).or_default().push((sum(rules.currency, cut)?.minor(), p.priority, Reverse(p.id), n)),
        }
    }
    groups.values_mut().for_each(|g| g.sort_unstable());
    waiting.sort_by_key(|(priority, w)| (*priority, w.promotion));
    loop {
        let best = groups.values().filter_map(|g| g.last().map(|best| best.3));
        let (mut goods, fallen) = c.apply(single.iter().copied().chain(best))?;
        // Others have already made the goods of the best one free. Then everything is counted without it: the next of its
        // group may have another turn.
        let group = |n: usize| promotions[n].exclusive_group.as_deref();
        let replaced = fallen.iter().find(|(n, _)| group(*n).and_then(|g| groups.get(g)).is_some_and(|g| g.len() > 1));
        if let Some((n, why)) = replaced {
            refused.push(refuse(*n, why.clone()));
            group(*n).and_then(|g| groups.get_mut(g)?.pop());
            continue;
        }
        refused.extend(fallen.into_iter().map(|(n, why)| refuse(n, why)));
        refused.extend(groups.values().flat_map(|g| g.iter().rev().skip(1)).map(|(.., n)| refuse(*n, Refusal::Better)));
        goods.refused = refused;
        goods.waiting = waiting.into_iter().map(|w| w.1).collect();
        return Ok(goods);
    }
}

impl Counter<'_> {
    /// All of these together, and those of them that have found nothing to take.
    fn apply(&self, chosen: impl Iterator<Item = usize>) -> Result<(Goods, Vec<(usize, Refusal)>), MoneyError> {
        let mut chosen: Vec<usize> = chosen.collect();
        // On certain goods first, then on the whole order. Each takes its part of what the ones before it have left.
        chosen.sort_by_key(|n| {
            let p = &self.promotions[*n];
            (p.conditions.is_for_all(), Reverse(p.priority), p.id)
        });
        let line =
            |(l, full): (&Line, &Money)| PricedLine { id: l.id, taxes: l.taxes.clone(), full: *full, discounts: vec![], left: *full };
        let mut lines: Vec<PricedLine> = self.lines.iter().zip(&self.full).map(line).collect();
        let (mut applied, mut fallen) = (Vec::new(), Vec::new());
        for n in chosen {
            let p = &self.promotions[n];
            let left: Vec<Money> = lines.iter().map(|l| l.left).collect();
            let cut = match self.cut(p, &left)? {
                Ok(cut) => cut,
                Err(why) => {
                    fallen.push((n, why));
                    continue;
                }
            };
            let number = applied.len();
            for (l, off) in lines.iter_mut().zip(&cut).filter(|(_, off)| !off.is_zero()) {
                l.left = l.left.checked_sub(*off)?;
                l.discounts.push((number, *off));
            }
            applied.push(Applied { promotion: p.id, code: p.code.clone(), amount: sum(self.rules.currency, cut)? });
        }
        Ok((Goods { rules: self.rules, lines, charges: vec![], applied, refused: vec![], waiting: vec![] }, fallen))
    }
    /// Why its conditions do not let it work.
    fn trouble(&self, of: &Conditions) -> Result<Option<Refusal>, MoneyError> {
        let fits: Vec<bool> = self.lines.iter().map(|l| of.is_for(l)).collect();
        if !fits.contains(&true) { Ok(Some(Refusal::NoGoods)) } else { self.too_little(of, &fits) }
    }
    /// `left` is what other discounts have not taken. Conditions look at full prices: a discount must not switch off
    /// another one.
    fn cut(&self, p: &Promotion, left: &[Money]) -> Result<Cut, MoneyError> {
        let (rules, of) = (self.rules, &p.conditions);
        let zero = Money::zero(rules.currency);
        if let Some(why) = self.trouble(of)? {
            return Ok(Err(why));
        }
        let fits: Vec<bool> = self.lines.iter().map(|l| of.is_for(l)).collect();
        let for_it = |n: usize| if fits[n] { left[n] } else { zero };
        let open: Vec<Money> = (0..left.len()).map(for_it).collect();
        let whole = sum(rules.currency, open.iter().copied())?;
        let divide = |m: Money| m.allocate(&open.iter().map(|m| weight(*m)).collect::<Vec<_>>());
        let cut: Vec<Money> = match &p.effect {
            // Of the sum and not of every line, so that ten percent of the order are ten percent to the last cent.
            Effect::Percent { percent } => {
                let percent = (*percent).clamp(Decimal::ZERO, Decimal::ONE_HUNDRED);
                divide(part(whole, percent, Decimal::ONE_HUNDRED, rules.rounding)?)
            }
            Effect::Amount { amounts } => match amount(amounts, rules.currency)? {
                None => return Ok(Err(Refusal::Currency)),
                Some(a) => divide(least(a, whole)),
            },
            Effect::Each { amounts } => match amounts.get(rules.currency.code()) {
                None => return Ok(Err(Refusal::Currency)),
                Some(a) => {
                    let off = UnitPrice::new(*a, rules.currency)?;
                    let one = |(l, left): (&super::Line, &Money)| Ok(least(off.extend(l.qty, rules.rounding)?, *left));
                    self.lines.iter().zip(&open).map(one).collect::<Result<_, MoneyError>>()?
                }
            },
            Effect::Free { take, free } => match self.free(&open, &fits, *take, *free)? {
                Ok(cut) => cut,
                Err(why) => return Ok(Err(why)),
            },
            // It takes nothing off goods.
            Effect::FreeDelivery { .. } => return Ok(Err(Refusal::NothingLeft)),
        };
        if cut.iter().all(Money::is_zero) {
            return Ok(Err(Refusal::NothingLeft));
        }
        Ok(Ok(cut))
    }
    fn too_little(&self, of: &Conditions, fits: &[bool]) -> Result<Option<Refusal>, MoneyError> {
        if !of.min_total.is_empty() {
            let Some(min) = amount(&of.min_total, self.rules.currency)? else { return Ok(Some(Refusal::Currency)) };
            let left = min.checked_sub(self.total)?;
            if left.minor() > 0 {
                return Ok(Some(Refusal::MinTotal { left }));
            }
        }
        if let Some(min) = of.min_qty {
            let there: Decimal = self.lines.iter().zip(fits).filter(|(_, fits)| **fits).map(|(l, _)| l.qty.value()).sum();
            if there < min {
                return Ok(Some(Refusal::MinQty { left: min.saturating_sub(there) }));
            }
        }
        Ok(None)
    }
    /// Of every three pieces the cheapest is free, beginning with the dearest three. So nobody gains by making two orders
    /// of one, and one more thing in the cart never makes the others dearer. A piece costs what other discounts have left
    /// of its price: nobody is given more than they would pay.
    fn free(&self, open: &[Money], fits: &[bool], take: u32, free: u32) -> Result<Cut, MoneyError> {
        let (take, free) = (u64::from(take), u64::from(free.min(take)));
        // Goods by weight have no pieces, and what is free already is not a gift.
        let count = |n: usize| {
            let qty = self.lines[n].qty.value();
            let there = fits[n] && !open[n].is_zero() && qty.is_integer();
            there.then(|| qty.to_u64()).flatten().map(|q| (n, q))
        };
        let mut pieces: Vec<(usize, u64)> = (0..self.lines.len()).filter_map(count).collect();
        let all = pieces.iter().map(|p| p.1).fold(0, u64::saturating_add);
        if all < take {
            return Ok(Err(Refusal::MinQty { left: take.saturating_sub(all).into() }));
        }
        let price = |(n, there): &(usize, u64)| Decimal::from(open[*n].minor()).checked_div((*there).into()).unwrap_or_default();
        pieces.sort_by_cached_key(|p| (Reverse(price(p)), p.0));
        // How many of the first `n` pieces are gifts. What is left after the last complete set gives nothing.
        let sets = |n: u64| (n.checked_div(take).unwrap_or(0), n.checked_rem(take).unwrap_or(0));
        let gifts = |n: u64| {
            let (whole, rest) = if n >= sets(all).0.saturating_mul(take) { (sets(all).0, 0) } else { sets(n) };
            whole.saturating_mul(free).saturating_add(rest.saturating_sub(take.saturating_sub(free)))
        };
        let mut cut = vec![Money::zero(self.rules.currency); self.lines.len()];
        let mut before = 0_u64;
        for (n, there) in pieces {
            let after = before.saturating_add(there);
            let now = gifts(after).saturating_sub(gifts(before));
            before = after;
            if now > 0 {
                cut[n] = part(open[n], now.into(), there.into(), self.rules.rounding)?;
            }
        }
        Ok(Ok(cut))
    }
}
