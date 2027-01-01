//! Use cases. Every change of data goes through a [`Command`], every read through a [`Query`],
//! no matter whether it was started by the admin UI, the API, the CLI or a module.
//!
//! SQL lives right here: PostgreSQL is the only supported database, so hiding it behind
//! repository traits would only add code.

pub mod access;
pub mod api_client;
pub mod audit;
pub mod auth;
pub mod cart;
pub mod catalog;
pub mod content;
pub mod error;
pub mod exec;
mod html;
pub mod inventory;
pub mod mail;
pub mod media;
pub mod order;
pub mod promotion;
pub mod queue;
mod search;
pub mod secrets;
pub mod selling;
pub mod settings;
pub mod staff;
pub mod store;
pub mod storefront;
pub mod system;
pub mod tax;
pub mod thumbnail;
pub mod worker;

#[cfg(feature = "testing")]
pub mod testing;

pub use access::{Actor, Permission, Scope, Who};
pub use error::{AppError, Result};
pub use exec::{App, Command, Ctx, Event, Query, ReadCtx};
pub use rc_db::Time;
