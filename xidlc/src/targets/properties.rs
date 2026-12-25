//! Shared compiler, driver, and target property keys.

use std::collections::HashMap;

/// Raw IDL source property passed to frontend parsing stages.
pub const IDL_PROPERTY: &str = "idl";

/// Canonical target language property passed through frontend stages.
pub const TARGET_LANG_PROPERTY: &str = "target_lang";

/// Requested HIR projection kind (`"rpc"`, `"http"`, or `"jsonrpc"`).
pub const HIR_KIND_PROPERTY: &str = "hir_kind";

/// Generator execution scope (`"unit"` or `"compilation"`).
pub const GENERATION_SCOPE_PROPERTY: &str = "generation_scope";

/// Serialized version map carried alongside projected artifacts.
pub const VERSION_MAP_PROPERTY: &str = "version_map";

/// Generator property carrying dependency mounts into the parser.
pub const MOUNT_PROPERTY: &str = "xidl_mounts";

/// Generator property enabling generated file metadata headers.
pub const ENABLE_METADATA_PROPERTY: &str = "enable_metadata";

/// Generator property enabling client code generation.
pub const ENABLE_CLIENT_PROPERTY: &str = "enable_client";

/// Generator property enabling server code generation.
pub const ENABLE_SERVER_PROPERTY: &str = "enable_server";

/// Generator property enabling mock code generation.
pub const MOCK_PROPERTY: &str = "mock";

/// Compiler version exposed to generator templates.
pub const XIDLC_VERSION_PROPERTY: &str = "xidlc_version";

/// Compiler short git hash exposed to generator templates.
pub const XIDLC_SHORTHASH_PROPERTY: &str = "xidlc_shorthash";

/// Generator property selecting the OpenAPI document version.
pub const OPENAPI_VERSION_PROPERTY: &str = "openapi_version";

/// Internal-only property keys stripped before exposing `opt` to templates.
const INTERNAL_TEMPLATE_KEYS: [&str; 3] = [IDL_PROPERTY, TARGET_LANG_PROPERTY, MOUNT_PROPERTY];

/// Filters compiler-internal keys out of generator properties for template rendering.
pub struct TemplateProperties;

impl TemplateProperties {
    /// Returns a template-safe copy of `props` with internal-only keys removed.
    pub fn sanitize(
        props: &HashMap<String, serde_json::Value>,
    ) -> HashMap<String, serde_json::Value> {
        let mut filtered = props.clone();
        for key in INTERNAL_TEMPLATE_KEYS {
            filtered.remove(key);
        }
        filtered
    }
}
