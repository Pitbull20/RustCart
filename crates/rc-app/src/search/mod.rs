//! Search by words.
//!
//! A product is a set of words without endings, each with a weight that depends on where it stands. A query becomes
//! the same words, and those that the shop does not know are looked for among similar ones. The database finds and
//! counts, and the best of what it has found are put in order here, where there is more to compare than it can see.

mod index;
mod rank;
mod understand;

pub(crate) use index::refresh;
pub(crate) use rank::Seen;
pub(crate) use understand::Understood;
