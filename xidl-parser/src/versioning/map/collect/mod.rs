//! Collects shallow type and HTTP facts from projected HIR.

pub(super) mod render;
mod types;

pub(super) use types::collect_types;
