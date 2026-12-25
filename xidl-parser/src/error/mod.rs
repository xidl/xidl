//! Typed parser and API versioning errors.

mod versioning;

use crate::diagnostic::{Diagnostic, DiagnosticBag};
use std::error::Error;
use std::fmt;

pub use versioning::VersioningError;

/// Errors raised while turning IDL source into a typed AST or validated HIR.
#[derive(Debug, Clone)]
pub enum ParseError {
    /// Free-form parse failure.
    Message(String),
    /// Source bytes that are not valid UTF-8.
    Utf8Error(std::str::Utf8Error),
    /// A tree-sitter node that did not match the expected grammar shape.
    UnexpectedNode(String),
    /// Failure reported by tree-sitter itself.
    TreeSitterError(String),
    /// Structured syntax or validation diagnostics collected by a pass.
    Diagnostics(Vec<Diagnostic>),
    /// Failure reported by API versioning analysis or projection.
    Versioning(VersioningError),
}

impl ParseError {
    /// Fails with the first recorded error message when `bag` contains any errors.
    pub fn check_diagnostics(bag: &DiagnosticBag) -> ParserResult<()> {
        if let Some(first) = bag.first_error() {
            return Err(Self::Message(first.message.clone()));
        }
        Ok(())
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message(message) => f.write_str(message),
            Self::Utf8Error(err) => write!(f, "{err}"),
            Self::UnexpectedNode(node) => write!(f, "Unexpected node: {node}"),
            Self::TreeSitterError(message) => write!(f, "TreeSitterError: {message}"),
            Self::Diagnostics(diagnostics) => {
                for (idx, diagnostic) in diagnostics.iter().enumerate() {
                    if idx > 0 {
                        f.write_str("; ")?;
                    }
                    f.write_str(&diagnostic.message)?;
                }
                Ok(())
            }
            Self::Versioning(error) => write!(f, "{error}"),
        }
    }
}

impl Error for ParseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Utf8Error(err) => Some(err),
            Self::Versioning(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::str::Utf8Error> for ParseError {
    fn from(err: std::str::Utf8Error) -> Self {
        Self::Utf8Error(err)
    }
}

impl From<VersioningError> for ParseError {
    fn from(err: VersioningError) -> Self {
        Self::Versioning(err)
    }
}

/// Result type for parser operations.
pub type ParserResult<T> = Result<T, ParseError>;
