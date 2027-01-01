//! Modules: WebAssembly components with declared permissions.
//!
//! A module cannot reach anything by itself. Files, sockets and environment do not exist for it;
//! the network, settings, storage and its own database schema are given by the host one call at a time.

mod bindings;
mod blocks;
mod commands;
pub mod compile;
mod guest_db;
mod host;
mod journal;
mod lanes;
mod manager;
mod manifest;
mod money;
pub mod net;
mod package;
mod quota;
mod runtime;
pub mod schemas;

#[cfg(feature = "testing")]
pub mod testing;

pub use bindings::host::types::{Address, CallContext, ModuleError, Money, ParcelLine};
pub use blocks::{Ask, ModuleBlock, Said, Shown};
pub use commands::{LogView, ModuleView, PackageView};
pub use host::{Commerce, NoCommerce, ShipmentData};
pub use manager::{Asked, Inspection, InstallOptions, Modules, Obstacle, Shares};
pub use manifest::{API, Access, AdminPage, Manifest, Permissions};
pub use package::{Package, pack};
pub use runtime::{CallError, Label, Limits, Module, Rate, RateRequest, Request, Runtime, Stats, Tracking};
