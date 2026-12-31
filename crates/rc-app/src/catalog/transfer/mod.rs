//! Products in a spreadsheet: one line for a variant, the same columns out and in. An exported file that is
//! imported back changes nothing.
//!
//! An empty cell means "leave it", so a file with only SKUs and prices is a normal file. A lone dash removes
//! the value.

mod columns;
mod export;
mod import;
mod refs;

pub use columns::{Column, HeaderCell};
pub use export::Export;
pub use import::{
    CancelImport, GetImport, IMPORT, ImportPortion, ImportRowError, ImportRowView, ImportView, ListImportRows, ListImports, MAX_FILE,
    StartImport, upload,
};

/// Between several categories, choices and stores in one cell.
const SEPARATOR: char = ';';
/// Between levels of a category.
const LEVEL: &str = ">";
/// What removes a value.
const REMOVE: &str = "-";
