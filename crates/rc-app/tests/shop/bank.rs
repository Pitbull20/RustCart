//! A bank that keeps its own books. Whatever goes wrong between it and the shop, in the end both have to say the same.

use rc_app::order::payment::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use uuid::Uuid;

pub const BANK_ID: &str = "test.bank";

/// What goes wrong the next time the shop asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    None,
    /// The question is lost.
    Before,
    /// It is done, and the answer is lost.
    After,
    /// It says no.
    Refuses,
}
#[derive(Clone, Debug, Default)]
pub struct Account {
    pub minor: i64,
    pub currency: String,
    pub held: i64,
    pub got: i64,
    pub thinks: bool,
    /// It has thought it over, and the answer was no.
    pub thought_better: bool,
    pub declined: u32,
    /// By our keys, or by the names that the bank itself has given.
    pub back: BTreeMap<String, i64>,
    pub disputed: i64,
    pub let_go: i64,
    pub closed: bool,
    /// What it has been asked for, by our keys.
    pub asked: BTreeSet<String>,
}
impl Account {
    pub fn left(&self) -> i64 {
        self.got - self.back.values().sum::<i64>() - self.disputed
    }
}
#[derive(Default)]
pub struct Bank {
    pub accounts: Mutex<HashMap<Uuid, Account>>,
    faults: Mutex<VecDeque<Fault>>,
    pub min: Mutex<Option<i64>>,
    pub closed_for_good: Mutex<bool>,
    /// It does not recognize our keys: what is asked twice is done twice.
    pub forgets: Mutex<bool>,
    /// Its module is switched off.
    pub away: Mutex<bool>,
    /// The next page is opened at once, and the shop hears of it when somebody rings.
    pub slow: Mutex<Option<Arc<Notify>>>,
    /// Its customer pays while this page is being closed, and the money is held.
    pub at_closing: Mutex<Option<Uuid>>,
    /// What it answers instead of the truth.
    pub saying: Mutex<Option<Report>>,
}
impl Bank {
    pub fn next(&self, faults: &[Fault]) {
        self.faults.lock().unwrap().extend(faults);
    }
    pub fn calm(&self) {
        self.faults.lock().unwrap().clear();
    }
    fn fault(&self) -> Fault {
        self.faults.lock().unwrap().pop_front().unwrap_or(Fault::None)
    }
    pub fn with<T>(&self, payment: Uuid, f: impl FnOnce(&mut Account) -> T) -> T {
        f(self.accounts.lock().unwrap().get_mut(&payment).expect("the bank has never heard of it"))
    }
    /// The owner gives money back in the account of the bank.
    pub fn gives_back(&self, payment: Uuid, minor: i64) {
        self.with(payment, |a| {
            if minor <= a.left() {
                let name = format!("cabinet-{}", a.back.len());
                a.back.insert(name, minor);
            }
        });
    }
    /// The customer types the number of the card. `false` if the page does not take it any more.
    pub fn pays(&self, payment: Uuid) -> bool {
        self.with(payment, |a| {
            let open = !a.closed;
            if open {
                (a.got, a.closed, a.thinks) = (a.minor, true, false);
            }
            open
        })
    }
    pub fn holds(&self, payment: Uuid) {
        self.with(payment, |a| (a.held, a.closed) = (a.minor, true));
    }
    /// Everything that it knows, every time.
    pub fn report(&self, payment: Uuid) -> Report {
        if let Some(r) = self.saying.lock().unwrap().clone().filter(|r| r.payment == payment) {
            return r;
        }
        let a = self.accounts.lock().unwrap().get(&payment).cloned().expect("an account");
        let op = |kind, state, minor, reference: String, key| Operation {
            kind,
            state,
            minor,
            currency: a.currency.clone(),
            reference,
            key,
            at: None,
            note: String::new(),
        };
        let mut all = Vec::new();
        for n in 0..a.declined {
            all.push(op(Kind::Capture, State::Failed, a.minor, format!("no-{n}-{payment}"), None));
        }
        if a.held > 0 {
            all.push(op(Kind::Authorize, State::Succeeded, a.held, format!("hold-{payment}"), None));
        }
        if a.let_go > 0 {
            all.push(op(Kind::Void, State::Succeeded, a.let_go, format!("void-{payment}"), None));
        }
        // A capture has our key only if it was we who asked for it.
        let ours = a.asked.iter().find(|k| a.held > 0 && a.got > 0 && !a.back.contains_key(*k) && k.parse::<Uuid>().is_ok()).cloned();
        if a.thinks {
            all.push(op(Kind::Capture, State::Pending, a.minor, format!("pay-{payment}"), None));
        } else if a.got > 0 {
            all.push(op(Kind::Capture, State::Succeeded, a.got, format!("pay-{payment}"), ours));
        } else if a.thought_better {
            all.push(op(Kind::Capture, State::Failed, a.minor, format!("pay-{payment}"), None));
        }
        for (key, minor) in &a.back {
            let ours = (key.parse::<Uuid>().is_ok() && !*self.forgets.lock().unwrap()).then(|| key.clone());
            all.push(op(Kind::Refund, State::Succeeded, *minor, format!("re-{key}"), ours));
        }
        if a.disputed > 0 {
            all.push(op(Kind::Chargeback, State::Succeeded, a.disputed, format!("dp-{payment}"), None));
        }
        Report { payment, reference: Some(format!("bank-{payment}")), operations: all, closed: a.closed, test: false }
    }
    /// Asks, and then the line may break.
    fn over_the_line<T>(&self, work: impl FnOnce() -> Result<T, Trouble>) -> Result<T, Trouble> {
        let fault = self.fault();
        let lost = || Trouble::Unclear("nobody has answered".into());
        match fault {
            Fault::None => work(),
            Fault::Before => Err(lost()),
            Fault::After => work().and_then(|_| Err(lost())),
            Fault::Refuses => Err(Trouble::Refused("not with us".into())),
        }
    }
}
/// What the bank sends by itself.
pub fn message(payment: Uuid) -> Hook {
    Hook { headers: vec![("signature".into(), "good".into())], query: String::new(), body: payment.to_string().into_bytes() }
}
impl Gateways for Bank {
    fn providers(&self) -> Vec<Provider> {
        let methods = BTreeMap::from([("card".to_string(), BTreeMap::from([("en".to_string(), "Card".to_string())]))]);
        vec![Provider { id: BANK_ID.into(), name: BTreeMap::from([("en".into(), "Bank".into())]), methods, listens: true }]
    }
    fn offers<'a>(&'a self, _: &'a str, _: &'a At) -> Answer<'a, BTreeMap<String, Range>> {
        Box::pin(async {
            if *self.closed_for_good.lock().unwrap() {
                return Err(Trouble::NotConfigured("no key".into()));
            }
            Ok(BTreeMap::from([("card".into(), Range { min: *self.min.lock().unwrap(), max: None })]))
        })
    }
    fn start<'a>(&'a self, _: &'a str, at: &'a At, s: &'a Start) -> Answer<'a, Started> {
        Box::pin(async {
            let opened = self.over_the_line(|| {
                let mut all = self.accounts.lock().unwrap();
                let a =
                    all.entry(s.payment).or_insert_with(|| Account { minor: s.minor, currency: at.currency.clone(), ..Default::default() });
                assert_eq!(
                    (a.minor, &a.currency, s.key.as_str()),
                    (s.minor, &at.currency, s.payment.to_string().as_str()),
                    "the same request"
                );
                drop(all);
                Ok(Started { step: Step::Go(format!("https://bank.example/{}", s.payment)), report: self.report(s.payment) })
            });
            let slow = self.slow.lock().unwrap().take();
            if let Some(bell) = slow {
                bell.notified().await;
            }
            opened
        })
    }
    fn fetch<'a>(&'a self, _: &'a str, _: &'a At, p: &'a Known) -> Answer<'a, Report> {
        Box::pin(async {
            self.over_the_line(|| {
                if !self.accounts.lock().unwrap().contains_key(&p.id) {
                    return Ok(Report::nothing_new(p.id));
                }
                Ok(self.report(p.id))
            })
        })
    }
    fn ask<'a>(&'a self, _: &'a str, _: &'a At, p: &'a Known, ask: Ask, key: &'a str) -> Answer<'a, Report> {
        Box::pin(async move {
            self.over_the_line(|| {
                if !self.accounts.lock().unwrap().contains_key(&p.id) {
                    return Ok(Report { closed: true, ..Report::nothing_new(p.id) });
                }
                let forgets = *self.forgets.lock().unwrap();
                let heard = self.with(p.id, |a| !a.asked.insert(key.into()));
                if let Ask::Capture { again, minor } | Ask::Refund { again, minor } = ask {
                    assert!(again || !heard, "the shop has asked already, and does not say so");
                    if forgets && again {
                        // As the contract wants it: not once more, and a person will look into it.
                        let mut r = self.report(p.id);
                        let (reference, key) = (format!("maybe-{key}"), Some(key.to_string()));
                        let (kind, state, note) = (Kind::Refund, State::Pending, "look into the cabinet".into());
                        r.operations
                            .insert(0, Operation { kind, state, minor, currency: p.currency.clone(), reference, key, at: None, note });
                        return Ok(r);
                    }
                }
                if matches!(ask, Ask::Void { .. }) && self.at_closing.lock().unwrap().take_if(|x| *x == p.id).is_some() {
                    self.holds(p.id);
                }
                self.with(p.id, |a| match ask {
                    Ask::Capture { .. } if a.got > 0 && heard => Ok(()),
                    Ask::Capture { minor, .. } if a.got == 0 && a.let_go == 0 && minor <= a.held => {
                        a.got = minor;
                        Ok(())
                    }
                    Ask::Capture { .. } => Err(Trouble::Refused("nothing is held".into())),
                    Ask::Refund { minor: m, .. } => {
                        if !a.back.contains_key(key) && m > a.left() {
                            return Err(Trouble::Refused("there is not so much".into()));
                        }
                        a.back.entry(key.into()).or_insert(m);
                        Ok(())
                    }
                    Ask::Void { release } => {
                        a.closed = true;
                        if a.got == 0 && (release || a.held == 0) {
                            (a.let_go, a.thought_better, a.thinks) = (a.held, a.thinks, false);
                        }
                        Ok(())
                    }
                })?;
                Ok(self.report(p.id))
            })
        })
    }
    fn receive<'a>(&'a self, _: &'a str, _: &'a At, hook: &'a Hook) -> Answer<'a, Vec<Report>> {
        Box::pin(async move {
            if *self.away.lock().unwrap() {
                return Err(Trouble::Absent(BANK_ID.into()));
            }
            if !hook.headers.contains(&("signature".into(), "good".into())) {
                return Err(Trouble::Refused("the signature is wrong".into()));
            }
            let id = String::from_utf8_lossy(&hook.body).parse().map_err(|_| Trouble::Refused("what?".into()))?;
            Ok(vec![self.report(id)])
        })
    }
}
