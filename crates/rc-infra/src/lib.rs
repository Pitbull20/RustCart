//! What sits between the core and the machine: configuration, keys, passwords, files, logging.

pub mod config;
pub mod files;
pub mod keyring;
pub mod mail;
pub mod password;
pub mod telemetry;
pub mod totp;

pub use config::Config;
pub use files::Files;
pub use keyring::{Keyring, Sealed};
pub use mail::{Letter, MailServer, MailTrouble, Security};
