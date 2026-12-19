use crate::generate::rust::util::rust_ident;
use itertools::Itertools;
use xidl_parser::hir;

const RUNTIME: &str = "::xidl_jsonrpc";

struct BoundResolver;

impl BoundResolver {
    fn positive(bound: Option<&hir::PositiveIntConst>) -> Option<i64> {
        bound
            .and_then(|value| hir::const_expr_to_i64(&value.0))
            .filter(|value| *value > 0)
    }
}

pub(super) fn jsonrpc_type(ty: &hir::TypeSpec) -> String {
    match ty {
        hir::TypeSpec::IntegerType(value) => rust_integer_type(value),
        hir::TypeSpec::FloatingPtType => "f64".to_string(),
        hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => "char".to_string(),
        hir::TypeSpec::Boolean => "bool".to_string(),
        hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
            "serde_json::Value".to_string()
        }
        hir::TypeSpec::ScopedName(value) => render_scoped_name(value),
        hir::TypeSpec::SequenceType(seq) => {
            let elem = jsonrpc_type(&seq.ty);
            match BoundResolver::positive(seq.len.as_ref()) {
                Some(max) => format!("{RUNTIME}::BoundedVec<{elem}, {max}>"),
                None => format!("Vec<{elem}>"),
            }
        }
        hir::TypeSpec::StringType(value) => match BoundResolver::positive(value.bound.as_ref()) {
            Some(max) => format!("{RUNTIME}::BoundedString<{max}>"),
            None => "String".to_string(),
        },
        hir::TypeSpec::WideStringType(value) => {
            match BoundResolver::positive(value.bound.as_ref()) {
                Some(max) => format!("{RUNTIME}::BoundedString<{max}>"),
                None => "String".to_string(),
            }
        }
        hir::TypeSpec::FixedPtType(_) => "f64".to_string(),
        hir::TypeSpec::MapType(map) => {
            let key = jsonrpc_type(&map.key);
            let value = jsonrpc_type(&map.value);
            match BoundResolver::positive(map.len.as_ref()) {
                Some(max) => format!("{RUNTIME}::BoundedMap<{key}, {value}, {max}>"),
                None => format!("BTreeMap<{key}, {value}>"),
            }
        }
        hir::TypeSpec::TemplateType(value) => format!(
            "{}<{}>",
            rust_ident(&value.ident),
            value
                .args
                .iter()
                .map(jsonrpc_type)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn render_scoped_name(value: &hir::ScopedName) -> String {
    let path = value.name.iter().map(|part| rust_ident(part)).join("::");
    if value.is_root {
        format!("::{path}")
    } else {
        path
    }
}

fn rust_integer_type(value: &hir::IntegerType) -> String {
    match value {
        hir::IntegerType::Char | hir::IntegerType::I8 => "i8".to_string(),
        hir::IntegerType::UChar | hir::IntegerType::Octet | hir::IntegerType::U8 => {
            "u8".to_string()
        }
        hir::IntegerType::U16 => "u16".to_string(),
        hir::IntegerType::U32 => "u32".to_string(),
        hir::IntegerType::U64 => "u64".to_string(),
        hir::IntegerType::I16 => "i16".to_string(),
        hir::IntegerType::I32 => "i32".to_string(),
        hir::IntegerType::I64 => "i64".to_string(),
    }
}
