//! What LiqPay does not remember for us, or says only once.
//!
//! LiqPay has neither ids of refunds nor protection from a repeated one: the same request sent twice gives the money back
//! twice. So everything that moves money is written down before it is sent, and a refund that is written down is never sent
//! again. If the answer is lost, it waits until LiqPay names the sum that has gone back, or a person looks into its cabinet.
//!
//! How much has gone back, and whether a hold was ever taken, its documentation promises only in messages and not in answers
//! to `status`. So that is kept here too, and it only grows: an old message, or the same one again, changes nothing.
//!
//! There is one record for a payment, and it changes as a whole (`compare-and-set`), so of two calls at once only one goes
//! first. Payments that were simply paid have none.

use rustcart_sdk::serde::{Deserialize, Serialize};
use rustcart_sdk::{ModuleError, Result, kv, serde_json};
use std::time::{SystemTime, UNIX_EPOCH};

/// Nobody waits for an answer longer than for half a minute, but LiqPay may still be working on the request.
const ON_ITS_WAY: u64 = 10 * 60;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(crate = "rustcart_sdk::serde", default)]
pub struct Journal {
    /// The shop has been told that money is on its way.
    pub coming: bool,
    /// How many times it was on its way, and then the customer had to begin anew.
    pub lost: u32,
    /// How much was held, if the money was to be held first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<i64>,
    /// And then it was taken, by us or in the cabinet. Afterwards a hold that was let go and money that was given back have
    /// the same status.
    pub taken: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<Capture>,
    /// When we have asked to let the hold go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub let_go: Option<u64>,
    /// The largest total that LiqPay has ever said to have gone back.
    pub returned: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refunds: Vec<Refund>,
}
/// The last time that the shop has asked to take a hold.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(crate = "rustcart_sdk::serde")]
pub struct Capture {
    pub key: String,
    pub minor: i64,
    pub at: u64,
    /// LiqPay has answered that it is done. Until then it proves nothing.
    pub done: bool,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(crate = "rustcart_sdk::serde")]
pub struct Refund {
    /// Of the shop. `None`: the owner has done it in the cabinet of LiqPay.
    pub key: Option<String>,
    pub minor: i64,
    pub state: State,
    /// What LiqPay has said about it.
    #[serde(default)]
    pub why: String,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(crate = "rustcart_sdk::serde", rename_all = "lowercase")]
pub enum State {
    /// Ours: maybe it has arrived, maybe not. Of the cabinet: something has gone back, and nobody has said how much.
    Sent,
    /// LiqPay has said yes, and will send the money when new payments bring it.
    Agreed,
    /// It was sent, and then a person has looked into the cabinet and said that it is not there.
    GivenUp,
    Done,
    Refused,
}
/// What LiqPay says about money that has gone back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Back {
    Nothing,
    /// In total.
    Exactly(i64),
    Something,
}

impl Refund {
    pub fn sent(key: &str, minor: i64) -> Self {
        Refund { key: Some(key.into()), minor, state: State::Sent, why: "LiqPay has not answered".into() }
    }
    fn cabinet(minor: i64, state: State) -> Self {
        Refund { key: None, minor, state, why: String::new() }
    }
    fn waits(&self) -> bool {
        self.key.is_some() && [State::Sent, State::Agreed].contains(&self.state)
    }
    fn unknown(&self) -> bool {
        self.key.is_none() && self.state == State::Sent
    }
    pub fn becomes(&mut self, state: State, why: impl Into<String>) {
        (self.state, self.why) = (state, why.into());
    }
}

impl Journal {
    fn sum(&self, which: impl Fn(&Refund) -> bool) -> i64 {
        self.refunds.iter().filter(|r| which(r)).map(|r| r.minor).sum()
    }
    pub fn refund(&mut self, key: &str) -> Option<&mut Refund> {
        self.refunds.iter_mut().find(|r| r.key.as_deref() == Some(key))
    }
    /// Money has gone back in the cabinet, and nobody has said how much.
    pub fn unknown(&self) -> bool {
        self.refunds.iter().any(Refund::unknown)
    }

    /// Makes room for one more refund, or says that there is none.
    ///
    /// The shop never asks for more than is left, and for it everything that still waits is not left. So if the sum fits only
    /// without those that wait here, a person has looked and told the shop that one of them has never gone. If it goes all
    /// the same, LiqPay names a larger total one day, and then it is told.
    pub fn make_room(&mut self, paid: i64, minor: i64) -> bool {
        let done = self.sum(|r| r.state == State::Done);
        if self.unknown() || paid - done < minor {
            return false;
        }
        while paid - done - self.sum(Refund::waits) < minor {
            let Some(oldest) = self.refunds.iter_mut().find(|r| r.waits()) else { return false };
            oldest.state = State::GivenUp;
        }
        true
    }

    /// Compares what has gone back with what is written here. LiqPay names only the total, so what is ours and what the owner
    /// has done in its cabinet is found out by subtraction. Conclusions are drawn only from sums; a status without a sum
    /// proves nothing about ours, because LiqPay says `reversed` already when it has only agreed.
    pub fn learn(&mut self, back: Back, paid: i64) {
        let total = match back {
            Back::Nothing => return,
            Back::Exactly(total) => total.min(paid),
            Back::Something => {
                // After a refund of ours it is no wonder. Otherwise somebody has done something in the cabinet.
                if !self.refunds.iter().any(|r| r.waits() || r.state == State::Done || r.unknown()) {
                    self.refunds.push(Refund::cabinet(paid, State::Sent));
                }
                return;
            }
        };
        let mut more = total - self.sum(|r| r.state == State::Done);
        if more <= 0 {
            return;
        }
        let waiting = self.sum(Refund::waits);
        if more >= waiting {
            self.refunds.iter_mut().filter(|r| r.waits()).for_each(|r| r.becomes(State::Done, ""));
            more -= waiting;
        } else {
            // One of them, and then it is clear which. Otherwise a person decides.
            if let Some(r) = self.refunds.iter_mut().rev().find(|r| r.waits() && r.minor == more) {
                r.becomes(State::Done, "");
            }
            return;
        }
        if more == 0 {
            return;
        }
        if let Some(r) = self.refunds.iter_mut().find(|r| r.unknown()) {
            (r.minor, r.state) = (more, State::Done);
        } else if let Some(r) = self.refunds.iter_mut().rev().find(|r| r.state == State::GivenUp && r.minor == more) {
            r.becomes(State::Done, "");
        } else {
            self.refunds.push(Refund::cabinet(more, State::Done));
        }
    }

    /// The money may be taken at this very moment, and then letting the hold go would give it back instead.
    pub fn being_taken(&self, now: u64) -> bool {
        self.capture.as_ref().is_some_and(|c| !c.done && now < c.at + ON_ITS_WAY)
    }
    pub fn being_let_go(&self, now: u64) -> bool {
        self.let_go.is_some_and(|at| now < at + ON_ITS_WAY)
    }
}
pub fn clock() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Changes the record of a payment and returns it as it is now. `f` may be called more than once.
pub fn change<T>(store: &str, payment: &str, mut f: impl FnMut(&mut Journal) -> T) -> Result<(Journal, T)> {
    let slot = format!("payment:{payment}");
    for _ in 0..10 {
        let old = kv::get(Some(store), &slot);
        let was: Journal = match &old {
            // A record that cannot be read must not look like one that is not there.
            Some(v) => serde_json::from_slice(v)?,
            None => Journal::default(),
        };
        let mut now = was.clone();
        let out = f(&mut now);
        if now == was
            || kv::compare_and_set(Some(store), &slot, old.as_deref(), &serde_json::to_vec(&now)?).map_err(ModuleError::Temporary)?
        {
            return Ok((now, out));
        }
    }
    Err(ModuleError::Temporary("somebody else is busy with this payment".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Line<'a> = (&'a str, i64, State);
    fn journal(refunds: &[Line]) -> Journal {
        let refund = |(key, minor, state): &Line| Refund {
            key: (!key.is_empty()).then(|| key.to_string()),
            minor: *minor,
            state: *state,
            why: String::new(),
        };
        Journal { refunds: refunds.iter().map(refund).collect(), ..Journal::default() }
    }
    fn lines(j: &Journal) -> Vec<Line<'_>> {
        j.refunds.iter().map(|r| (r.key.as_deref().unwrap_or_default(), r.minor, r.state)).collect()
    }
    use Back::*;
    use State::*;

    #[track_caller]
    fn check(before: &[Line], back: Back, expected: &[Line]) {
        let mut j = journal(before);
        // The same twice changes nothing.
        for _ in 0..2 {
            j.learn(back, 100);
            assert_eq!(lines(&j), expected, "{before:?} {back:?}");
        }
    }

    #[test]
    fn refunds_of_the_cabinet_are_what_is_left_after_ours() {
        check(&[], Nothing, &[]);
        check(&[], Exactly(30), &[("", 30, Done)]);
        check(&[("a", 30, Done)], Exactly(30), &[("a", 30, Done)]);
        check(&[("a", 30, Done)], Exactly(50), &[("a", 30, Done), ("", 20, Done)]);
        check(&[("", 20, Done)], Exactly(50), &[("", 20, Done), ("", 30, Done)]);
        check(&[("a", 30, Done), ("", 20, Done)], Exactly(50), &[("a", 30, Done), ("", 20, Done)]);
        check(&[("a", 30, Done)], Exactly(10), &[("a", 30, Done)]);
        check(&[("a", 30, Refused)], Exactly(30), &[("a", 30, Refused), ("", 30, Done)]);
        check(&[], Exactly(500), &[("", 100, Done)]);
    }
    #[test]
    fn lost_answer_is_found_only_by_its_sum() {
        for waits in [Sent, Agreed] {
            check(&[("a", 30, waits)], Something, &[("a", 30, waits)]);
            check(&[("a", 30, waits)], Exactly(30), &[("a", 30, Done)]);
            check(&[("a", 30, waits)], Exactly(45), &[("a", 30, Done), ("", 15, Done)]);
            check(&[("a", 30, waits)], Exactly(20), &[("a", 30, waits)]);
        }
        check(&[("a", 30, Sent), ("b", 10, Sent)], Exactly(10), &[("a", 30, Sent), ("b", 10, Done)]);
        check(&[("a", 30, Sent), ("b", 10, Sent)], Exactly(30), &[("a", 30, Done), ("b", 10, Sent)]);
        check(&[("a", 10, Sent), ("b", 10, Sent)], Exactly(10), &[("a", 10, Sent), ("b", 10, Done)]);
        check(&[("a", 30, Sent), ("b", 10, Sent)], Exactly(20), &[("a", 30, Sent), ("b", 10, Sent)]);
    }
    #[test]
    fn status_without_a_sum_is_a_question_and_not_an_answer() {
        check(&[], Something, &[("", 100, Sent)]);
        check(&[("a", 30, Refused)], Something, &[("a", 30, Refused), ("", 100, Sent)]);
        check(&[("a", 30, Done)], Something, &[("a", 30, Done)]);
        // And then the sum becomes known.
        check(&[("", 100, Sent)], Exactly(40), &[("", 40, Done)]);
        check(&[("", 100, Sent)], Exactly(100), &[("", 100, Done)]);
    }
    #[test]
    fn what_a_person_has_given_up_makes_room_and_is_told_if_it_comes() {
        let mut j = journal(&[("a", 60, Sent)]);
        assert!(j.make_room(100, 40) && j.refunds[0].state == Sent, "both fit, so nobody has given it up");
        assert!(j.make_room(100, 60));
        assert_eq!(lines(&j), [("a", 60, GivenUp)]);
        j.refunds.push(Refund::sent("b", 60));
        // The total is that of the new one: it is the one that waits.
        j.learn(Exactly(60), 100);
        assert_eq!(lines(&j), [("a", 60, GivenUp), ("b", 60, Done)]);
        // And now the old one has gone too, as far as there was money.
        check(&[("a", 40, GivenUp), ("b", 60, Done)], Exactly(100), &[("a", 40, Done), ("b", 60, Done)]);
        check(&[("a", 60, GivenUp), ("b", 60, Done)], Exactly(100), &[("a", 60, GivenUp), ("b", 60, Done), ("", 40, Done)]);

        for (before, minor) in [(vec![("a", 60, Done)], 50), (vec![("", 100, Sent)], 10), (vec![], 101)] {
            let mut j = journal(&before);
            assert!(!j.make_room(100, minor), "{before:?} {minor}");
            assert_eq!(lines(&j), before, "nothing is given up in vain");
        }
        // Only as many as it takes, and the oldest first.
        let mut j = journal(&[("a", 30, Sent), ("b", 30, Agreed), ("c", 30, Sent)]);
        assert!(j.make_room(100, 30));
        assert_eq!(lines(&j), [("a", 30, GivenUp), ("b", 30, Agreed), ("c", 30, Sent)]);
    }
    #[test]
    fn taking_and_letting_go_do_not_meet() {
        let capture = |done| Some(Capture { key: "k".into(), minor: 1, at: 1_000, done });
        let j = Journal { capture: capture(false), let_go: Some(1_000), ..Journal::default() };
        assert!(j.being_taken(1_000 + ON_ITS_WAY - 1) && j.being_let_go(1_000 + ON_ITS_WAY - 1));
        assert!(!j.being_taken(1_000 + ON_ITS_WAY) && !j.being_let_go(1_000 + ON_ITS_WAY));
        assert!(!Journal { capture: capture(true), ..Journal::default() }.being_taken(1_000));
    }
    #[test]
    fn journal_survives_being_written_down() {
        let mut j = journal(&[("a", 1, Sent), ("", 2, Done), ("b", 3, GivenUp)]);
        for _ in 0..2 {
            assert_eq!(serde_json::from_slice::<Journal>(&serde_json::to_vec(&j).unwrap()).unwrap(), j);
            (j.held, j.taken, j.let_go, j.returned) = (Some(5), true, Some(6), 7);
            j.capture = Some(Capture { key: "k".into(), minor: 1, at: 2, done: true });
        }
        assert_eq!(serde_json::from_str::<Journal>("{}").unwrap(), Journal::default());
    }
}
