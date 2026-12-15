//! Codegen and lint plugin contracts: shared types plus a small synchronous RPC.
//!
//! Built-in generators are called in-process. External plugins (`xidl-<lang>`)
//! speak the NDJSON stdio protocol defined in [`ipc`].

mod compilation;
mod ipc;
mod plugin;

pub use compilation::{
    COMPILATION_FORMAT, CompilationInput, CompilationUnit, UnitImport, VersionInput,
};
pub use ipc::*;
pub use plugin::*;
