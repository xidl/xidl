use serde::{Deserialize, Serialize};

use crate::hir;

/// Document-level metadata extracted from `#pragma xidlc` directives.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcDocumentMeta {
    /// Declared package name from `#pragma xidlc package`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Declared contract version from `#pragma xidlc version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Projected JSON-RPC contract document ready for code and OpenRPC generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcHirDocument {
    /// Original lowered specification carrying data types and declarations.
    pub spec: hir::Specification,
    /// Document-level package and version metadata parsed from pragmas.
    #[serde(default)]
    pub document: JsonRpcDocumentMeta,
    /// Projected JSON-RPC interfaces and methods.
    pub interfaces: Vec<JsonRpcInterface>,
}

/// Projected JSON-RPC interface containing its RPC methods and attribute watch streams.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcInterface {
    /// Interface identifier as declared in IDL.
    pub ident: String,
    /// Enclosing module path segments.
    pub module_path: Vec<String>,
    /// Annotations attached to the interface declaration.
    pub annotations: Vec<hir::Annotation>,
    /// Projected JSON-RPC methods derived from operations and attributes.
    pub methods: Vec<JsonRpcMethod>,
    /// Watch stream bindings derived from `@server_stream` attributes.
    pub watch_methods: Vec<JsonRpcWatchMethod>,
}

/// Projected JSON-RPC method definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcMethod {
    /// Whether the method originated from an operation or an attribute accessor.
    pub source: JsonRpcMethodSource,
    /// Unary or streaming invocation kind for the method.
    pub kind: JsonRpcMethodKind,
    /// Local Rust/IDL method name.
    pub name: String,
    /// Wire JSON-RPC method name.
    pub rpc_name: String,
    /// Annotations attached to the source operation or attribute.
    pub annotations: Vec<hir::Annotation>,
    /// Ordered request parameter fields.
    pub request_fields: Vec<JsonRpcField>,
    /// Ordered response output fields.
    pub response_fields: Vec<JsonRpcField>,
    /// Shape of the JSON-RPC result payload.
    pub response_kind: JsonRpcResponseKind,
    /// Stream item type for streaming methods, if applicable.
    pub stream_item: Option<hir::TypeSpec>,
}

/// Projected watch stream descriptor generated for a `@server_stream` attribute.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcWatchMethod {
    /// Name of the attribute getter paired with this watch stream.
    pub getter_name: String,
    /// Name of the watch stream helper paired with this attribute.
    #[serde(default)]
    pub watch_name: String,
    /// Type emitted on each watch stream event.
    pub item_ty: hir::TypeSpec,
    /// Wire JSON-RPC method name for subscribing to attribute changes.
    pub stream_rpc_name: String,
}

/// Source IDL construct from which a [`JsonRpcMethod`] was projected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JsonRpcMethodSource {
    /// Declared interface operation.
    Operation,
    /// Synthesized attribute getter.
    AttributeGet,
    /// Synthesized attribute setter.
    AttributeSet,
    /// Synthesized `@server_stream` attribute watch source.
    AttributeStreamSource,
}

/// Invocation pattern of a projected JSON-RPC method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JsonRpcMethodKind {
    /// Single request and single response.
    Unary,
    /// Single request producing a server-to-client stream.
    ServerStream,
    /// Client-to-server stream producing a single response.
    ClientStream,
    /// Bidirectional message stream.
    BidiStream,
    /// Server-side stream source synthesized for a watched attribute.
    StreamSource,
}

/// Shape of the response payload produced by a [`JsonRpcMethod`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JsonRpcResponseKind {
    /// Void return with no output parameters.
    Empty,
    /// Non-void return value with no output parameters.
    SingleReturn,
    /// Void return with a single output parameter.
    SingleOutput,
    /// Multiple outputs combining return value and/or output parameters.
    MultiOutput,
}

/// Projected input or output field in a JSON-RPC request or response object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcField {
    /// Local field identifier.
    pub name: String,
    /// Wire JSON property name after rename rules.
    pub wire_name: String,
    /// Lowered HIR type of the field.
    pub ty: hir::TypeSpec,
    /// Annotations attached to the source parameter or return value.
    pub annotations: Vec<hir::Annotation>,
    /// Whether the field must be present on the wire.
    pub required: bool,
    /// Whether the field represents the return value or a parameter.
    pub source: JsonRpcFieldSource,
}

/// Origin of a [`JsonRpcField`] in the source operation signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JsonRpcFieldSource {
    /// Operation return value.
    Return,
    /// Operation parameter.
    Param,
}
