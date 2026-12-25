//! Typed AST debug output stage.

use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::ArtifactFile;
use xidl_parser::hir::ParserProperties;
use xidl_parser::versioning;

/// Emits a serialized typed AST directly from an already-parsed specification.
pub struct TypedAstGen;

impl TypedAstGen {
    /// Serializes `typed` as JSON without reparsing source, rejecting API version selection.
    pub fn emit(
        &self,
        typed: &xidl_parser::typed_ast::Specification,
        input: String,
        props: &ParserProperties,
    ) -> IdlcResult<ArtifactFile> {
        Self::reject_version_selection(props)?;
        Ok(ArtifactFile {
            path: input,
            content: serde_json::to_string(typed)?,
        })
    }

    fn reject_version_selection(props: &ParserProperties) -> IdlcResult<()> {
        let selected = props.contains_key(versioning::API_VERSION_PROPERTY)
            || props.contains_key(versioning::API_VERSIONS_PROPERTY);
        if !selected {
            return Ok(());
        }
        Err(IdlcError::rpc(
            "xidl versioning: typed-ast output does not apply an API version selection; use the hir target or a generator target instead",
        ))
    }
}
