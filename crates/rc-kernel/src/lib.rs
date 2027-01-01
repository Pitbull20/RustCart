//! Shared concepts with no I/O: money, identifiers, language, clock.

mod clock;
pub mod fluent;
mod id;
mod locale;
pub mod money;
mod slug;

pub use clock::{Clock, ManualClock, SystemClock};
pub use id::{Id, IdError};
pub use locale::{Locale, LocaleError};
pub use money::{Currency, Money, MoneyError, Quantity, Rounding, UnitPrice};
pub use slug::slug;
