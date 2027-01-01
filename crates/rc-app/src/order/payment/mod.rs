//! Money that somebody else takes for the shop: a module, or the trial one that only pretends.
//!
//! * A provider tells *operations*, see [`Report`], and the sums are counted from their journal by the database. The same
//!   thing told twice is counted once, and an old message cannot erase a newer one.
//! * No transaction is open while a provider is being asked. What it answers is written down by [`take::TakeReport`], and
//!   by nothing else, whether it came as an answer, as a message or was asked about later.
//! * An answer that is not clear is not a refusal. The same is asked again with the same key, or a person decides.

mod act;
mod begin;
mod hook;
mod take;
mod till;
mod trial;

pub use act::{CaptureOrder, CheckPayment, RefundOrder, SettleOperation};
pub(super) use act::{close_all, give_all_back};
pub use begin::{ChangeOrder, Next, OfCart, Step, next_step, of_cart};
pub(crate) use hook::forget_old;
pub use hook::{MOST_BODY, SaveHook};
pub(super) use take::confirm;
pub use till::{CHECKS, Choice, Offers, Provider, Till, on_trial};
pub use trial::{TRIAL, TrialAnswer};

use futures::future::BoxFuture;
use rc_db::Time;
use rc_kernel::Money;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Authorize,
    Capture,
    Refund,
    Void,
    Chargeback,
    ChargebackReversal,
}
impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Authorize => "authorize",
            Kind::Capture => "capture",
            Kind::Refund => "refund",
            Kind::Void => "void",
            Kind::Chargeback => "chargeback",
            Kind::ChargebackReversal => "chargeback_reversal",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Succeeded,
    Failed,
}
impl State {
    fn key(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Succeeded => "succeeded",
            State::Failed => "failed",
        }
    }
}
/// One thing that has happened to the money at the provider.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    pub kind: Kind,
    pub state: State,
    pub minor: i64,
    pub currency: String,
    /// What the provider calls it.
    pub reference: String,
    /// Ours, if we have asked for it.
    pub key: Option<String>,
    pub at: Option<Time>,
    pub note: String,
}
/// What has become of a payment.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub payment: Uuid,
    pub reference: Option<String>,
    pub operations: Vec<Operation>,
    /// The customer cannot pay it any more.
    pub closed: bool,
    /// No real money.
    pub test: bool,
}
impl Report {
    pub fn nothing_new(payment: Uuid) -> Self {
        Report { payment, reference: None, operations: vec![], closed: false, test: false }
    }
}

/// For whom a provider is asked. Its settings may be different in every store.
#[derive(Clone, Debug)]
pub struct At {
    pub store: Uuid,
    pub locale: String,
    pub currency: String,
}
/// A payment that the provider has heard of.
#[derive(Clone, Debug)]
pub struct Known {
    pub id: Uuid,
    pub reference: Option<String>,
    pub minor: i64,
    pub currency: String,
}
#[derive(Clone, Debug)]
pub struct Start {
    pub payment: Uuid,
    pub method: String,
    pub minor: i64,
    /// `Order UA-1001, My shop`
    pub title: String,
    pub expires_at: Time,
    pub back: String,
    pub hook: String,
    pub key: String,
}
#[derive(Clone, Debug)]
pub struct Started {
    pub step: Step,
    pub report: Report,
}
/// What we ask for after the customer has paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// `again`: the same may have been asked already, and nobody knows whether it was heard.
    Capture {
        minor: i64,
        again: bool,
    },
    Refund {
        minor: i64,
        again: bool,
    },
    /// Make sure that nobody pays any more. Money that is held is let go only if the shop says `release`: otherwise somebody has
    /// paid while the question was on its way, and that is the answer.
    Void {
        release: bool,
    },
}
/// What has come to the address for messages, as it was.
#[derive(Clone, Debug, Default)]
pub struct Hook {
    pub headers: Vec<(String, String)>,
    pub query: String,
    pub body: Vec<u8>,
}
/// How much one method takes, if it cares.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Range {
    pub min: Option<i64>,
    pub max: Option<i64>,
}
impl Range {
    fn holds(&self, sum: Money) -> bool {
        self.min.is_none_or(|m| sum.minor() >= m) && self.max.is_none_or(|m| sum.minor() <= m)
    }
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Trouble {
    /// It has said no, and will say the same again.
    #[error("{0}")]
    Refused(String),
    /// The owner has not finished its settings.
    #[error("{0}")]
    NotConfigured(String),
    /// Nobody knows whether it has been done.
    #[error("{0}")]
    Unclear(String),
    /// The module is switched off or cannot do it.
    #[error("there is no {0} now")]
    Absent(String),
}
pub type Answer<'a, T> = BoxFuture<'a, Result<T, Trouble>>;

/// Everybody who takes money. `rc_modules` is one, and tests have their own.
pub trait Gateways: Send + Sync {
    /// Those that are switched on, for the owner to choose from.
    fn providers(&self) -> Vec<Provider>;
    /// Domains where it may send customers, and where the page of the shop may send a form.
    fn sends_to(&self, _provider: &str) -> Vec<String> {
        vec![]
    }
    /// By methods.
    fn offers<'a>(&'a self, provider: &'a str, at: &'a At) -> Answer<'a, BTreeMap<String, Range>>;
    fn start<'a>(&'a self, provider: &'a str, at: &'a At, start: &'a Start) -> Answer<'a, Started>;
    fn fetch<'a>(&'a self, provider: &'a str, at: &'a At, payment: &'a Known) -> Answer<'a, Report>;
    fn ask<'a>(&'a self, provider: &'a str, at: &'a At, payment: &'a Known, ask: Ask, key: &'a str) -> Answer<'a, Report>;
    /// `Refused`: it is a forgery.
    fn receive<'a>(&'a self, provider: &'a str, at: &'a At, hook: &'a Hook) -> Answer<'a, Vec<Report>>;
}
