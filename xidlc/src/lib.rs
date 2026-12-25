#[cfg(feature = "cli")]
pub mod cli;
pub mod diagnostic;
pub mod driver;
pub mod error;
pub mod fmt;
pub mod generate;
pub mod import;
pub mod jsonrpc;
pub mod library;
pub(crate) mod macros;
#[cfg(feature = "gen-openapi")]
pub mod openapi;
pub mod targets;
pub mod units;
#[cfg(feature = "cli")]
mod version_diff;
#[cfg(feature = "cli")]
mod version_lock;

pub use driver::generate_from_source;
