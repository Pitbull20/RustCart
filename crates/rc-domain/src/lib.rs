//! Rules of commerce as plain functions. They see no database, clock or network: the same input always gives the
//! same result, so a million cases can be checked in a second.

pub mod address;
pub mod picking;
pub mod quantity;
pub mod quote;
pub mod tax;
pub mod words;
