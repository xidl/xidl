use convert_case::{Case, Casing};
use xidl_parser::hir;
use xidl_parser::jsonrpc_hir::{JsonRpcInterface, JsonRpcMethod, JsonRpcMethodSource};

use crate::generate::rust_jsonrpc::ident::RustIdent;
use crate::generate::rust_jsonrpc::scope::TypeIndex;

/// Computes PascalCase wrapper struct names and JSON-RPC wire method names.
pub(super) struct WrapperNames;

impl WrapperNames {
    /// Builds `<Interface><Method>Result` in PascalCase without raw prefixes.
    pub(super) fn response_struct(interface_name: &str, method_name: &str) -> String {
        let iface = RustIdent::stem(interface_name);
        let method = RustIdent::stem(method_name);
        format!(
            "{}{}Result",
            iface.to_case(Case::Pascal),
            method.to_case(Case::Pascal)
        )
    }

    /// Builds `<Interface><Method>Params` in PascalCase without raw prefixes.
    pub(super) fn params_struct(interface_name: &str, method_name: &str) -> String {
        let iface = RustIdent::stem(interface_name);
        let method = RustIdent::stem(method_name);
        format!(
            "{}{}Params",
            iface.to_case(Case::Pascal),
            method.to_case(Case::Pascal)
        )
    }

    /// Computes the wire JSON-RPC method name honoring `@name`, `@rename`, and `@rename_all`.
    pub(super) fn rpc_method_name(
        index: &TypeIndex,
        interface: &JsonRpcInterface,
        method: &JsonRpcMethod,
    ) -> String {
        let raw_default = Self::join_dotted(&interface.module_path, &interface.ident, &method.name);
        if method.rpc_name != raw_default {
            return method.rpc_name.clone();
        }

        let mut prefix = index.module_wire_segments(&interface.module_path);
        let iface_wire =
            hir::field_rename(&interface.annotations).unwrap_or_else(|| interface.ident.clone());
        prefix.push(iface_wire);

        match method.source {
            JsonRpcMethodSource::Operation => {
                if let Some(explicit) = hir::field_rename(&method.annotations) {
                    if explicit.contains('.') || explicit.contains('/') {
                        return explicit;
                    }
                    prefix.push(explicit);
                    return prefix.join(".");
                }
                let leaf = hir::effective_wire_name(
                    &method.name,
                    &method.annotations,
                    &interface.annotations,
                );
                prefix.push(leaf);
                prefix.join(".")
            }
            JsonRpcMethodSource::AttributeGet => {
                let leaf = match hir::field_rename(&method.annotations) {
                    Some(attr_wire) => format!("get_attribute_{attr_wire}"),
                    None => method.name.clone(),
                };
                prefix.push(leaf);
                prefix.join(".")
            }
            JsonRpcMethodSource::AttributeSet => {
                let leaf = match hir::field_rename(&method.annotations) {
                    Some(attr_wire) => format!("set_attribute_{attr_wire}"),
                    None => method.name.clone(),
                };
                prefix.push(leaf);
                prefix.join(".")
            }
            JsonRpcMethodSource::AttributeStreamSource => {
                let leaf = match hir::field_rename(&method.annotations) {
                    Some(attr_wire) => format!("watch_attribute_{attr_wire}"),
                    None => method.name.clone(),
                };
                prefix.push(leaf);
                prefix.join(".")
            }
        }
    }

    fn join_dotted(module_path: &[String], interface_name: &str, method_name: &str) -> String {
        let mut parts = module_path.to_vec();
        parts.push(interface_name.to_string());
        parts.push(method_name.to_string());
        parts.join(".")
    }
}
