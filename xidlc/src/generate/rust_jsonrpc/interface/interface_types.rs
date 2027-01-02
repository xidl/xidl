use crate::generate::rust::util::rust_integer_type;
use crate::generate::rust_jsonrpc::ident::RustIdent;
use crate::generate::rust_jsonrpc::scope::JsonRpcTypeScope;
use crate::generate::utils::positive_bound;
use itertools::Itertools;
use xidl_parser::hir;

const RT: &str = "::xidl_jsonrpc";
const STD_COLL: &str = "::std::collections";
const BTREE_MAP: &str = "BTreeMap";
const JSON_VAL: &str = "serde_json::Value";

/// Maps HIR `TypeSpec` nodes into Rust types within a [`JsonRpcTypeScope`].
#[derive(Clone, Copy)]
pub(super) struct JsonRpcTypeMapper<'a> {
    scope: JsonRpcTypeScope<'a>,
}

impl<'a> JsonRpcTypeMapper<'a> {
    /// Creates a type mapper resolving scoped names in `scope`.
    pub(super) fn new(scope: JsonRpcTypeScope<'a>) -> Self {
        Self { scope }
    }

    /// Renders `ty` into its Rust JSON-RPC type expression.
    pub(super) fn map(&self, ty: &hir::TypeSpec) -> String {
        let bounded = |name: &str, args: String| format!("{RT}::{name}<{args}>");
        match ty {
            hir::TypeSpec::IntegerType(value) => rust_integer_type(value),
            hir::TypeSpec::FloatingPtType | hir::TypeSpec::FixedPtType(_) => "f64".to_string(),
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => "char".to_string(),
            hir::TypeSpec::Boolean => "bool".to_string(),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                JSON_VAL.to_string()
            }
            hir::TypeSpec::ScopedName(value) => self.scope.render(value),
            hir::TypeSpec::SequenceType(seq) => {
                let elem = self.map(&seq.ty);
                match positive_bound(seq.len.as_ref()) {
                    Some(max) => bounded("BoundedVec", format!("{elem}, {max}")),
                    None => format!("Vec<{elem}>"),
                }
            }
            hir::TypeSpec::StringType(value) => match positive_bound(value.bound.as_ref()) {
                Some(max) => bounded("BoundedString", max.to_string()),
                None => "String".to_string(),
            },
            hir::TypeSpec::WideStringType(value) => match positive_bound(value.bound.as_ref()) {
                Some(max) => bounded("BoundedString", max.to_string()),
                None => "String".to_string(),
            },
            hir::TypeSpec::MapType(map) => {
                let key = self.map(&map.key);
                let value = self.map(&map.value);
                match positive_bound(map.len.as_ref()) {
                    Some(max) => bounded("BoundedMap", format!("{key}, {value}, {max}")),
                    None => format!("{STD_COLL}::{BTREE_MAP}<{key}, {value}>"),
                }
            }
            hir::TypeSpec::TemplateType(value) => format!(
                "{}<{}>",
                RustIdent::escape(&value.ident),
                value.args.iter().map(|arg| self.map(arg)).join(", ")
            ),
        }
    }
}
