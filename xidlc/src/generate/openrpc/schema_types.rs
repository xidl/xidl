use serde_json::{Value, json};
use xidl_parser::hir;

fn schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

pub(super) fn schema_for_type(ty: &hir::TypeSpec) -> Value {
    match ty {
        hir::TypeSpec::IntegerType(value) => integer_schema(value),
        hir::TypeSpec::FloatingPtType => json!({ "type": "number", "format": "double" }),
        hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => json!({ "type": "string" }),
        hir::TypeSpec::Boolean => json!({ "type": "boolean" }),
        hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
            json!({})
        }
        hir::TypeSpec::ScopedName(value) => schema_ref(&value.name.join(".")),
        hir::TypeSpec::SequenceType(seq) => {
            let mut out = json!({ "type": "array", "items": schema_for_type(&seq.ty) });
            if let Some(len) = &seq.len
                && let Some(size) = xidl_parser::hir::const_expr_to_i64(&len.0)
                && size >= 0
            {
                out["minItems"] = Value::Number((size as u64).into());
                out["maxItems"] = Value::Number((size as u64).into());
            }
            out
        }
        hir::TypeSpec::StringType(value) => {
            let mut out = json!({ "type": "string" });
            if let Some(len) = &value.bound
                && let Some(size) = xidl_parser::hir::const_expr_to_i64(&len.0)
                && size >= 0
            {
                out["maxLength"] = Value::Number((size as u64).into());
            }
            out
        }
        hir::TypeSpec::WideStringType(value) => {
            let mut out = json!({ "type": "string" });
            if let Some(len) = &value.bound
                && let Some(size) = xidl_parser::hir::const_expr_to_i64(&len.0)
                && size >= 0
            {
                out["maxLength"] = Value::Number((size as u64).into());
            }
            out
        }
        hir::TypeSpec::FixedPtType(_) => json!({ "type": "number", "format": "double" }),
        hir::TypeSpec::MapType(map) => json!({
            "type": "object",
            "additionalProperties": schema_for_type(&map.value),
        }),
        hir::TypeSpec::TemplateType(_) => json!({ "type": "object" }),
    }
}

fn integer_schema(value: &hir::IntegerType) -> Value {
    match value {
        hir::IntegerType::U64 => json!({ "type": "integer", "format": "int64", "minimum": 0 }),
        hir::IntegerType::U32
        | hir::IntegerType::U16
        | hir::IntegerType::U8
        | hir::IntegerType::UChar
        | hir::IntegerType::Octet => {
            json!({ "type": "integer", "format": "int32", "minimum": 0 })
        }
        hir::IntegerType::I64 => json!({ "type": "integer", "format": "int64" }),
        _ => json!({ "type": "integer", "format": "int32" }),
    }
}
