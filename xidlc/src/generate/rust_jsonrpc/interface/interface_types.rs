use crate::generate::rust::util::{rust_ident, rust_integer_type, rust_scoped_name};
use crate::generate::utils::positive_bound;
use itertools::Itertools;
use xidl_parser::hir;

const RT: &str = "::xidl_jsonrpc";
const STD_COLL: &str = "::std::collections";
const BTREE_MAP: &str = "BTreeMap";

pub(super) fn jsonrpc_type(ty: &hir::TypeSpec) -> String {
    let bounded = |ty: &str, a: String| format!("{RT}::{ty}<{a}>");
    match ty {
        hir::TypeSpec::IntegerType(value) => rust_integer_type(value),
        hir::TypeSpec::FloatingPtType => "f64".to_string(),
        hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => "char".to_string(),
        hir::TypeSpec::Boolean => "bool".to_string(),
        hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
            "serde_json::Value".to_string()
        }
        hir::TypeSpec::ScopedName(value) => rust_scoped_name(value),
        hir::TypeSpec::SequenceType(seq) => {
            let elem = jsonrpc_type(&seq.ty);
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
        hir::TypeSpec::FixedPtType(_) => "f64".to_string(),
        hir::TypeSpec::MapType(map) => {
            let key = jsonrpc_type(&map.key);
            let value = jsonrpc_type(&map.value);
            match positive_bound(map.len.as_ref()) {
                Some(max) => bounded("BoundedMap", format!("{key}, {value}, {max}")),
                None => format!("{STD_COLL}::{BTREE_MAP}<{key}, {value}>"),
            }
        }
        hir::TypeSpec::TemplateType(value) => format!(
            "{}<{}>",
            rust_ident(&value.ident),
            value.args.iter().map(jsonrpc_type).join(", ")
        ),
    }
}
