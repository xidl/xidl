#[cfg(test)]
mod tests;

pub(crate) use crate::http_annotations::cors::collect_cors;
pub use crate::http_annotations::cors::{HttpCorsProfile, effective_cors};
