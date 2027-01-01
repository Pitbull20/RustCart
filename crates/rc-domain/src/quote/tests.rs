use super::promotion::*;
use super::*;
use proptest::prelude::*;

fn uah() -> Currency {
    Currency::new("UAH", 2).unwrap()
}
fn dec(s: &str) -> Decimal {
    s.parse().unwrap()
}
fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}
fn rules(shown: Tax, tax_by: TaxBy) -> Rules {
    Rules { currency: uah(), shown, rounding: Rounding::HalfUp, tax_by }
}
/// The product and its category have the same number.
fn line(n: u128, price: &str, qty: &str, percent: &str) -> Line {
    Line {
        id: id(n),
        product: id(n),
        brand: None,
        categories: vec![id(100 + n)],
        unit: UnitPrice::new(dec(price), uah()).unwrap(),
        qty: Quantity::new(dec(qty)).unwrap(),
        taxes: vec![TaxPart { id: id(900), percent: dec(percent) }],
    }
}
fn off(n: u128, effect: Effect) -> Promotion {
    Promotion { id: id(n), code: None, priority: 0, exclusive_group: None, conditions: Conditions::default(), effect }
}
fn money(text: &str) -> Amounts {
    [("UAH".to_string(), dec(text))].into()
}
fn percent(p: &str) -> Effect {
    Effect::Percent { percent: dec(p) }
}
fn amount(a: &str) -> Effect {
    Effect::Amount { amounts: money(a) }
}
fn minor(all: impl IntoIterator<Item = Money>) -> Vec<i64> {
    all.into_iter().map(|m| m.minor()).collect()
}
fn count(lines: &[Line], promotions: &[Promotion]) -> Quote {
    quote(rules(Tax::Included, TaxBy::Line), lines, promotions).unwrap()
}

/// The table from the design, docs/design/05-commerce.md, without delivery.
#[test]
fn the_example_of_the_design() {
    let q = count(&[line(1, "149.90", "2", "20"), line(2, "59.90", "1", "20")], &[off(1, amount("50"))]);
    assert_eq!(minor(q.lines.iter().map(|l| l.full)), [29980, 5990]);
    assert_eq!(minor(q.lines.iter().map(|l| l.left)), [25813, 5157], "the last cent goes to the bigger remainder");
    assert_eq!(minor(q.lines.iter().map(|l| l.tax)), [4302, 860]);
    assert_eq!(minor(q.lines.iter().map(|l| l.net)), [21511, 4297]);
    assert_eq!(minor([q.full, q.discount, q.net, q.tax, q.gross]), [35970, 5000, 25808, 5162, 30970]);
}

#[test]
fn the_tax_is_rounded_where_the_country_wants() {
    let three = [line(1, "0.33", "1", "20"), line(2, "0.33", "1", "20"), line(3, "0.33", "1", "20")];
    let tax = |shown, by| quote(rules(shown, by), &three, &[]).unwrap();
    assert_eq!(minor(tax(Tax::Excluded, TaxBy::Line).lines.iter().map(|l| l.tax)), [7, 7, 7]);
    let whole = tax(Tax::Excluded, TaxBy::Document);
    assert_eq!((minor(whole.lines.iter().map(|l| l.tax)), whole.gross.minor()), (vec![7, 7, 6], 119), "20 % of 99 are 20 and not 21");
    assert_eq!(tax(Tax::Included, TaxBy::Document).tax.minor(), 17, "99 / 6 = 16.5");
}

#[test]
fn several_taxes_on_one_line_are_told_apart() {
    let mut l = line(1, "100", "1", "5");
    l.taxes.push(TaxPart { id: id(901), percent: dec("9.975") });
    let q = quote(rules(Tax::Excluded, TaxBy::Line), &[l, line(2, "10", "1", "5")], &[]).unwrap();
    assert_eq!((q.lines[0].tax.minor(), minor(q.lines[0].taxes.clone())), (1498, vec![500, 998]), "14.975 are 14.98");
    let all: Vec<(u128, i64, i64)> = q.taxes.iter().map(|t| (t.id.as_u128(), t.base.minor(), t.amount.minor())).collect();
    assert_eq!(all, [(901, 10000, 998), (900, 11000, 550)]);
}

#[test]
fn discounts_know_what_they_are_for() {
    let goods = [line(1, "100", "1", "0"), line(2, "200", "1", "0")];
    let only = |n: u128| Conditions { goods: Selection { categories: vec![id(100 + n)], ..Default::default() }, ..Default::default() };
    let except = Conditions { except: Selection { products: vec![id(1)], ..Default::default() }, ..Default::default() };
    let left = |p: &[Promotion]| minor(count(&goods, p).lines.iter().map(|l| l.left));
    assert_eq!(left(&[Promotion { conditions: only(1), ..off(1, percent("50")) }]), [5000, 20000]);
    assert_eq!(left(&[Promotion { conditions: except, ..off(1, amount("30")) }]), [10000, 17000]);
    assert_eq!(left(&[off(1, Effect::Each { amounts: money("150") })]), [0, 5000], "nothing costs less than nothing");
    // Certain goods first, whatever the priority: then ten percent are taken from what is left.
    let order = Promotion { priority: 9, ..off(1, percent("10")) };
    assert_eq!(left(&[order, Promotion { conditions: only(1), ..off(2, percent("50")) }]), [4500, 18000]);
}

#[test]
fn the_cheapest_pieces_are_free() {
    let goods = [line(1, "30", "2", "0"), line(2, "10", "2", "0"), line(3, "20", "2.5", "0")];
    let three = |goods: &[Line]| count(goods, &[off(1, Effect::Free { take: 3, free: 1 })]);
    assert_eq!(minor(three(&goods[..2]).lines.iter().map(|l| l.left)), [6000, 1000], "one of four");
    let many = [line(1, "30", "4", "0"), line(2, "10", "2", "0")];
    assert_eq!(minor(three(&many).lines.iter().map(|l| l.left)), [9000, 1000], "one of the dearest three, and one of the rest");
    assert_eq!(three(&goods[..1]).refused[0].why, Refusal::MinQty { left: dec("1") });
    assert_eq!(three(&goods[2..]).refused[0].why, Refusal::MinQty { left: dec("3") }, "what is weighed has no pieces");
}

#[test]
fn a_free_piece_costs_what_is_left_of_its_price() {
    let three = [line(1, "100", "3", "0")];
    let only = Conditions { goods: Selection { products: vec![id(1)], ..Default::default() }, ..Default::default() };
    let free = Effect::Free { take: 3, free: 1 };
    for (sale, pays) in [("30", 14000), ("50", 10000), ("70", 6000)] {
        let sale = Promotion { conditions: only.clone(), ..off(1, percent(sale)) };
        assert_eq!(count(&three, &[sale, off(2, free.clone())]).gross.minor(), pays);
    }
    // Whichever the owner has made first.
    for (a, b) in [(1, 2), (2, 1)] {
        assert_eq!(count(&three, &[off(a, percent("50")), off(b, free.clone())]).gross.minor(), 10000);
    }
    // The cheapest now, and not before the sale.
    let sale = Promotion { conditions: only, ..off(1, percent("90")) };
    let q = count(&[line(1, "100", "2", "0"), line(2, "30", "1", "0")], &[sale, off(2, free)]);
    assert_eq!(minor(q.lines.iter().map(|l| l.left)), [1000, 3000]);
}

#[test]
fn one_more_thing_never_makes_the_rest_dearer() {
    let three = [line(1, "100", "3", "0")];
    let all = off(1, Effect::Free { take: 3, free: 1 });
    for (sample, pays) in [("0", 20000), ("1", 20100)] {
        assert_eq!(count(&[three.to_vec(), vec![line(2, sample, "1", "0")]].concat(), std::slice::from_ref(&all)).gross.minor(), pays);
    }
    // A gift is not a piece that somebody has bought.
    let q = count(&[line(1, "100", "2", "0"), line(2, "0", "1", "0")], &[all]);
    assert_eq!(q.refused[0].why, Refusal::MinQty { left: dec("1") });
}

#[test]
fn a_customer_learns_why() {
    let goods = [line(1, "100", "2", "0")];
    let why = |c: Conditions, e: Effect| count(&goods, &[Promotion { code: Some("X".into()), conditions: c, ..off(1, e) }]).refused.pop();
    let of = |why| Some(Refused { promotion: id(1), code: Some("X".into()), why });
    let any = Conditions::default();
    assert_eq!(why(any.clone(), percent("10")), None);
    assert_eq!(
        why(Conditions { min_total: money("250.50"), ..any.clone() }, percent("10")),
        of(Refusal::MinTotal { left: Money::new(5050, uah()) })
    );
    assert_eq!(why(Conditions { min_qty: Some(dec("3")), ..any.clone() }, percent("10")), of(Refusal::MinQty { left: dec("1") }));
    let other = Selection { products: vec![id(7)], ..Default::default() };
    assert_eq!(why(Conditions { goods: other, ..any.clone() }, percent("10")), of(Refusal::NoGoods));
    assert_eq!(why(any.clone(), Effect::Amount { amounts: [("EUR".to_string(), dec("5"))].into() }), of(Refusal::Currency));
    assert_eq!(why(any, percent("0")), of(Refusal::NothingLeft));
}

#[test]
fn only_the_best_of_a_group_works() {
    let goods = [line(1, "100", "1", "0")];
    let one = |n, e| Promotion { exclusive_group: Some("one".into()), ..off(n, e) };
    let q = count(&goods, &[one(1, percent("10")), one(2, amount("25")), one(3, amount("25")), off(4, amount("5"))]);
    assert_eq!((q.applied.iter().map(|a| a.promotion.as_u128()).collect::<Vec<_>>(), q.gross.minor()), (vec![2, 4], 7000));
    assert!(q.refused.iter().all(|r| r.why == Refusal::Better) && q.refused.len() == 2);

    // The best one has nothing to take any more: its goods are free already. Then the next one works.
    let goods = [line(1, "100", "1", "0"), line(2, "60", "1", "0")];
    let only = |n| Conditions { goods: Selection { products: vec![id(n)], ..Default::default() }, ..Default::default() };
    let gift = Promotion { conditions: only(1), priority: 9, ..off(1, percent("100")) };
    let (best, next) = (one(2, percent("90")), one(3, percent("50")));
    let q = count(&goods, &[gift, Promotion { conditions: only(1), ..best }, Promotion { conditions: only(2), ..next }]);
    assert_eq!(q.gross.minor(), 3000);
    assert_eq!(q.refused, [Refused { promotion: id(2), code: None, why: Refusal::NothingLeft }]);

    // And it works in its own turn: on certain goods before the whole order.
    let goods = [line(1, "100", "2", "0"), line(2, "50", "1", "0")];
    let gift = Promotion { conditions: only(2), priority: 9, ..off(1, percent("100")) };
    let three = one(3, Effect::Free { take: 3, free: 1 });
    let fifth = Promotion { conditions: only(1), ..one(4, percent("20")) };
    assert_eq!(count(&goods, &[gift.clone(), off(2, amount("50")), fifth.clone()]).gross.minor(), 11000);
    assert_eq!(count(&goods, &[gift, off(2, amount("50")), three, fifth]).gross.minor(), 11000);
}

#[test]
fn what_is_saved_can_be_read_back() {
    let c = Conditions { min_total: money("100.50"), min_qty: Some(dec("2")), ..Default::default() };
    let text = serde_json::to_string(&c).unwrap();
    assert!(text.contains(r#""min_total":{"UAH":"100.50"}"#), "{text}");
    assert_eq!(serde_json::from_str::<Conditions>(&text).unwrap(), c);
    for e in [percent("10"), amount("5"), Effect::Each { amounts: money("5") }, Effect::Free { take: 3, free: 1 }] {
        assert_eq!(serde_json::from_str::<Effect>(&serde_json::to_string(&e).unwrap()).unwrap(), e);
    }
    assert!(serde_json::from_str::<Effect>(r#"{"kind":"percent","percent":"5","oops":1}"#).is_err());
}

// ---------- Any basket ----------

prop_compose! {
    fn any_line()(n in 0u128..8, cents in 0i64..5_000_000, places in 0u32..5, qty in 1i64..50, grams in prop::bool::weighted(0.2), taxes in prop::collection::vec(0i64..30_000, 0..3)) -> Line {
        Line {
            id: Uuid::nil(),
            product: id(n),
            brand: (n % 2 == 0).then(|| id(50 + n)),
            categories: vec![id(100 + n % 3)],
            unit: UnitPrice::new(Decimal::new(cents, places), uah()).unwrap(),
            qty: Quantity::new(if grams { Decimal::new(qty * 37, 3) } else { qty.into() }).unwrap(),
            taxes: taxes.into_iter().enumerate().map(|(k, p)| TaxPart { id: id(900 + k as u128), percent: Decimal::new(p, 3) }).collect(),
        }
    }
}
fn any_effect() -> impl Strategy<Value = Effect> {
    let some = || (0i64..300_000).prop_map(|c| Amounts::from([("UAH".to_string(), Decimal::new(c, 2))]));
    prop_oneof![
        (0i64..=100_000).prop_map(|p| Effect::Percent { percent: Decimal::new(p, 3) }),
        some().prop_map(|amounts| Effect::Amount { amounts }),
        some().prop_map(|amounts| Effect::Each { amounts }),
        (2u32..6, 1u32..3).prop_map(|(take, free)| Effect::Free { take, free }),
    ]
}
fn any_selection() -> impl Strategy<Value = Selection> {
    let some = |from: u128, to: u128| prop::collection::vec((from..to).prop_map(id), 0..2);
    (some(0, 8), some(100, 103), some(50, 58)).prop_map(|(products, categories, brands)| Selection { products, categories, brands })
}
prop_compose! {
    fn any_promotion()(effect in any_effect(), priority in 0i32..3, group in prop::option::of(0u8..2), goods in any_selection(), except in any_selection(), all in any::<bool>(), min in 0i64..100_000) -> Promotion {
        let goods = if all { Selection::default() } else { goods };
        let conditions = Conditions { min_total: Amounts::from([("UAH".to_string(), Decimal::new(min, 2))]), min_qty: None, goods, except };
        Promotion { id: Uuid::nil(), code: None, priority, exclusive_group: group.map(|g| g.to_string()), conditions, effect }
    }
}
proptest! {
    /// Another thing costs its own price at most.
    #[test]
    fn a_set_gains_from_every_piece(lines in prop::collection::vec(any_line(), 0..8), more in any_line(), take in 2u32..6, free in 1u32..3) {
        let set = [off(1, Effect::Free { take, free })];
        let pays = |l: &[Line]| quote(rules(Tax::Included, TaxBy::Line), l, &set).unwrap();
        let (before, after) = (pays(&lines), pays(&[lines.clone(), vec![more]].concat()));
        let own = after.lines.last().unwrap().full.minor();
        prop_assert!(after.gross.minor() <= before.gross.minor() + own + lines.len() as i64 + 1, "{} + {own} < {}", before.gross.minor(), after.gross.minor());
    }
}
/// `BASKETS=10000000 cargo test --release -p rc-domain any_basket` before a release.
fn cases() -> u32 {
    std::env::var("BASKETS").ok().and_then(|n| n.parse().ok()).unwrap_or(5_000)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    #[test]
    fn any_basket_adds_up(
        mut lines in prop::collection::vec(any_line(), 0..12),
        mut promotions in prop::collection::vec(any_promotion(), 0..6),
        included in any::<bool>(),
        by_line in any::<bool>(),
    ) {
        lines.iter_mut().enumerate().for_each(|(n, l)| l.id = id(n as u128));
        promotions.iter_mut().enumerate().for_each(|(n, p)| p.id = id(n as u128));
        let rules = rules(Tax::included(included), if by_line { TaxBy::Line } else { TaxBy::Document });
        let q = quote(rules, &lines, &promotions).unwrap();
        prop_assert_eq!(q.lines.len(), lines.len());
        let all = |f: fn(&QuotedLine) -> Money| q.lines.iter().map(|l| f(l).minor()).sum::<i64>();
        prop_assert_eq!([all(|l| l.full), all(|l| l.net), all(|l| l.tax), all(|l| l.gross)], [q.full, q.net, q.tax, q.gross].map(|m| m.minor()));
        prop_assert_eq!(q.net.minor() + q.tax.minor(), q.gross.minor());
        prop_assert_eq!(q.full.minor() - q.discount.minor(), if included { q.gross.minor() } else { q.net.minor() });
        for (l, of) in q.lines.iter().zip(&lines) {
            let off: i64 = l.discounts.iter().map(|d| d.1.minor()).sum();
            prop_assert!(l.left.minor() >= 0 && l.net.minor() >= 0 && l.tax.minor() >= 0 && l.discounts.iter().all(|d| d.1.minor() > 0));
            prop_assert_eq!(l.full.minor() - off, l.left.minor());
            prop_assert_eq!(l.net.minor() + l.tax.minor(), l.gross.minor());
            prop_assert_eq!(l.taxes.iter().map(|t| t.minor()).sum::<i64>(), l.tax.minor());
            // A discount never touches what it is not for.
            for (n, _) in &l.discounts {
                let p = &promotions[q.applied[*n].promotion.as_u128() as usize];
                prop_assert!(p.conditions.is_for(of));
            }
        }
        // Every promotion is either seen in the lines or explained, and each once.
        for (n, a) in q.applied.iter().enumerate() {
            let taken: i64 = q.lines.iter().flat_map(|l| &l.discounts).filter(|d| d.0 == n).map(|d| d.1.minor()).sum();
            prop_assert!(a.amount.minor() > 0 && taken == a.amount.minor());
            // One of three pieces is never more than a third of what they would cost without it.
            let p = &promotions[a.promotion.as_u128() as usize];
            if let Effect::Free { take, free } = p.effect {
                let before = |l: &QuotedLine| l.full.minor() - l.discounts.iter().filter(|d| d.0 < n).map(|d| d.1.minor()).sum::<i64>();
                let all: i64 = q.lines.iter().zip(&lines).filter(|(_, of)| p.conditions.is_for(of)).map(|(l, _)| before(l)).sum();
                prop_assert!(i128::from(taken) * i128::from(take) <= (i128::from(all) * i128::from(free.min(take))) + i128::from(take) * lines.len() as i128);
            }
        }
        let mut told: Vec<Uuid> = q.applied.iter().map(|a| a.promotion).chain(q.refused.iter().map(|r| r.promotion)).collect();
        told.sort();
        prop_assert_eq!(told, promotions.iter().map(|p| p.id).collect::<Vec<_>>());
        let groups: Vec<_> = q.applied.iter().filter_map(|a| promotions[a.promotion.as_u128() as usize].exclusive_group.clone()).collect();
        prop_assert_eq!(groups.iter().collect::<std::collections::HashSet<_>>().len(), groups.len());
        // Taxes by their kinds are the same tax.
        prop_assert_eq!(q.taxes.iter().map(|t| t.amount.minor()).sum::<i64>(), q.tax.minor());
    }

    /// The tax never differs from the exact one by more than half a cent for everything that is rounded at once.
    #[test]
    fn the_tax_is_exact_to_half_a_cent(lines in prop::collection::vec(any_line(), 1..12), included in any::<bool>()) {
        let same = TaxPart { id: id(900), percent: Decimal::from(20) };
        let lines: Vec<Line> = lines.into_iter().map(|l| Line { taxes: vec![same.clone()], ..l }).collect();
        let q = quote(rules(Tax::included(included), TaxBy::Document), &lines, &[]).unwrap();
        let exact = Decimal::from(q.full.minor()) * Decimal::from(20) / Decimal::from(if included { 120 } else { 100 });
        prop_assert!((Decimal::from(q.tax.minor()) - exact).abs() <= Decimal::new(5, 1));
    }
}

/// `cargo test --release -p rc-domain fifty_lines -- --ignored --nocapture`. The limit is in
/// docs/design/08-security-operations.md.
#[test]
#[ignore = "a measurement, and means something only in release"]
fn fifty_lines_are_counted_at_once() {
    let lines: Vec<Line> = (0..50).map(|n| line(n, "149.90", "3", "20")).collect();
    let only = |n: u128| Conditions { goods: Selection { categories: vec![id(100 + n % 50)], ..Default::default() }, ..Default::default() };
    let effects = [percent("7"), amount("50"), Effect::Each { amounts: money("3") }, Effect::Free { take: 3, free: 1 }];
    let promotions: Vec<Promotion> = (0..20u128)
        .map(|n| Promotion {
            conditions: if n % 2 == 0 { Conditions::default() } else { only(n) },
            ..off(n, effects[n as usize % 4].clone())
        })
        .collect();
    let mut all: Vec<std::time::Duration> = (0..2000)
        .map(|_| {
            let began = std::time::Instant::now();
            assert_eq!(count(&lines, &promotions).applied.len(), 20);
            began.elapsed()
        })
        .collect();
    all.sort();
    println!("fifty lines, twenty promotions: median {:?}, p95 {:?}", all[1000], all[1900]);
    assert!(all[1900] < std::time::Duration::from_millis(2));
}
