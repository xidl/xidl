//! `multipart/form-data` request builders and server extractors.

mod builder;
#[cfg(feature = "router")]
mod extractor;
#[cfg(test)]
mod tests;

pub use builder::MultipartBuilder;
#[cfg(feature = "router")]
pub use extractor::MultipartData;
