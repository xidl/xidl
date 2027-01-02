use serde_json::{Value, json};
use xidl_parser::hir;

use super::context::OpenRpcContext;

impl OpenRpcContext {
    pub(super) fn schema_for_type(&self, module_path: &[String], ty: &hir::TypeSpec) -> Value {
        match ty {
            hir::TypeSpec::IntegerType(value) => Self::integer_schema(value),
            hir::TypeSpec::FloatingPtType => json!({ "type": "number", "format": "double" }),
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => json!({ "type": "string" }),
            hir::TypeSpec::Boolean => json!({ "type": "boolean" }),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                json!({})
            }
            hir::TypeSpec::ScopedName(value) => {
                Self::schema_ref(&self.resolve_scoped_name(module_path, value))
            }
            hir::TypeSpec::SequenceType(seq) => {
                let mut out = json!({
                    "type": "array",
                    "items": self.schema_for_type(module_path, &seq.ty),
                });
                if let Some(len) = &seq.len
                    && let Some(size) = xidl_parser::hir::const_expr_to_i64(&len.0)
                    && size >= 0
                {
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
            hir::TypeSpec::MapType(map) => {
                let mut out = json!({
                    "type": "object",
                    "additionalProperties": self.schema_for_type(module_path, &map.value),
                });
                if let Some(len) = &map.len
                    && let Some(size) = xidl_parser::hir::const_expr_to_i64(&len.0)
                    && size >= 0
                {
                    out["maxProperties"] = Value::Number((size as u64).into());
                }
                out
            }
            hir::TypeSpec::TemplateType(_) => json!({ "type": "object" }),
        }
    }

    fn integer_schema(value: &hir::IntegerType) -> Value {
        match value {
            hir::IntegerType::U64 | hir::IntegerType::U32 => {
                json!({ "type": "integer", "format": "int64", "minimum": 0 })
            }
            hir::IntegerType::U16
            | hir::IntegerType::U8
            | hir::IntegerType::UChar
            | hir::IntegerType::Octet => {
                json!({ "type": "integer", "format": "int32", "minimum": 0 })
            }
            hir::IntegerType::I64 => json!({ "type": "integer", "format": "int64" }),
            _ => json!({ "type": "integer", "format": "int32" }),
        }
    }
}
