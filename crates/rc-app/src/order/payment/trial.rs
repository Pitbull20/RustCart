//! A provider that only pretends. An owner goes the whole way of a customer before there is any contract with a bank, and
//! so do our own tests. Everything paid with it is marked everywhere it is seen.

use super::{Answer, Ask, At, Gateways, Hook, Kind, Known, Operation, Provider, Range, Report, Start, Started, State, Step, Trouble};
use serde::Deserialize;
use std::collections::BTreeMap;
use uuid::Uuid;

pub const TRIAL: &str = "core.trial";
pub(super) const METHOD: &str = "card";
const LATER: &str = "later-";

/// What the visitor of its page has pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialAnswer {
    Pay,
    Decline,
    /// As with a transfer that a bank looks at: the money is there when somebody asks again.
    Later,
}

pub(super) struct Trial;
impl Trial {
    pub fn answer(p: &Known, answer: TrialAnswer) -> Report {
        let (reference, state) = match answer {
            TrialAnswer::Pay => (format!("trial-{}", p.id), State::Succeeded),
            TrialAnswer::Decline => (format!("trial-{}", p.id), State::Failed),
            TrialAnswer::Later => (format!("{LATER}{}", p.id), State::Pending),
        };
        Report {
            reference: Some(reference.clone()),
            closed: state != State::Pending,
            ..report(p, vec![operation(p, Kind::Capture, state, p.minor, reference, None)])
        }
    }
}
fn report(p: &Known, operations: Vec<Operation>) -> Report {
    Report { operations, test: true, ..Report::nothing_new(p.id) }
}
fn operation(p: &Known, kind: Kind, state: State, minor: i64, reference: String, key: Option<String>) -> Operation {
    let note = if state == State::Failed { "trial: declined" } else { "" }.into();
    Operation { kind, state, minor, currency: p.currency.clone(), reference, key, at: None, note }
}

impl Gateways for Trial {
    fn providers(&self) -> Vec<Provider> {
        let words = |all: &[(&str, &str)]| all.iter().map(|(l, t)| (l.to_string(), t.to_string())).collect::<BTreeMap<_, _>>();
        vec![Provider {
            id: TRIAL.into(),
            name: words(&[("en", "Trial payment"), ("uk", "Пробна оплата")]),
            methods: BTreeMap::from([(METHOD.into(), words(&[("en", "Without real money"), ("uk", "Без справжніх грошей")]))]),
            listens: false,
        }]
    }
    fn offers<'a>(&'a self, _: &'a str, _: &'a At) -> Answer<'a, BTreeMap<String, Range>> {
        Box::pin(async { Ok(BTreeMap::from([(METHOD.into(), Range::default())])) })
    }
    fn start<'a>(&'a self, _: &'a str, _: &'a At, start: &'a Start) -> Answer<'a, Started> {
        let report = Report { test: true, ..Report::nothing_new(start.payment) };
        Box::pin(async move { Ok(Started { step: Step::Go(format!("{}?trial", start.back)), report }) })
    }
    fn fetch<'a>(&'a self, _: &'a str, _: &'a At, p: &'a Known) -> Answer<'a, Report> {
        Box::pin(async move {
            Ok(match &p.reference {
                Some(r) if r.starts_with(LATER) => {
                    Report { closed: true, ..report(p, vec![operation(p, Kind::Capture, State::Succeeded, p.minor, r.clone(), None)]) }
                }
                _ => report(p, vec![]),
            })
        })
    }
    fn ask<'a>(&'a self, _: &'a str, _: &'a At, p: &'a Known, ask: Ask, key: &'a str) -> Answer<'a, Report> {
        Box::pin(async move {
            let (kind, minor) = match ask {
                Ask::Capture { minor, .. } => (Kind::Capture, minor),
                Ask::Refund { minor, .. } => (Kind::Refund, minor),
                Ask::Void { .. } => return Ok(Report { closed: true, ..report(p, vec![]) }),
            };
            let reference = format!("trial-{}", Uuid::now_v7());
            Ok(report(p, vec![operation(p, kind, State::Succeeded, minor, reference, Some(key.into()))]))
        })
    }
    fn receive<'a>(&'a self, _: &'a str, _: &'a At, _: &'a Hook) -> Answer<'a, Vec<Report>> {
        Box::pin(async { Err(Trouble::Refused("nobody writes here".into())) })
    }
}
