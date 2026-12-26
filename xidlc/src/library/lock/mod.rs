//! Dependency and plugin lockfile (`xidl.lock`) support.
//!
//! A lockfile sits beside `xidl.toml` and pins every remote Git dependency to
//! its exact commit SHA and every remote plugin to its exact release tag and
//! per-platform archive SHA-256 digests. Local `path` dependencies and `path`
//! plugins remain editable and are never recorded in `xidl.lock`.

mod model;
mod resolver;
mod validate;

#[cfg(test)]
mod tests;

pub use model::{LOCK_FILE_NAME, LOCK_SCHEMA_VERSION, LockedDependency, LockedPlugin, Lockfile};
pub use resolver::LockResolver;
