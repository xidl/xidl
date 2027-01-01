use serde_json::{Map, Value, json};
use xidl_parser::hir;

use super::annotations::doc_text;
use super::context::OpenRpcContext;
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name};

impl OpenRpcContext {
    pub(super) fn schema_for_struct(
        &self,
        module_path: &[String],
        members: &[hir::Member],
    ) -> Value {
        let mut properties = Map::new();
        let mut required = Vec::new();

        for member in members {
            let doc = doc_text(&member.annotations);
            for decl in &member.ident {
                let name = declarator_name(decl).to_string();
                let schema = apply_schema_description(
                    self.schema_for_decl(module_path, &member.ty, decl),
                    doc.clone(),
                );
                properties.insert(name.clone(), schema);
                if !member.is_optional() {
                    required.push(Value::String(name));
                }
            }
        }

        let mut out = json!({
            "type": "object",
            "properties": properties,
        });
        if !required.is_empty() {
            out["required"] = Value::Array(required);
        }
        out
    }

    pub(super) fn schema_for_union(&self, module_path: &[String], def: &hir::UnionDef) -> Value {
        let variants = def
            .case
            .iter()
            .map(|case| self.union_variant_schema(module_path, case))
            .collect::<Vec<_>>();

        if variants.is_empty() {
            json!({ "type": "object" })
        } else {
            json!({ "oneOf": variants })
        }
    }

    fn union_variant_schema(&self, module_path: &[String], case: &hir::Case) -> Value {
        let name = declarator_name(&case.element.value).to_string();
        let schema = apply_schema_description(
            self.schema_for_element(module_path, &case.element.ty, &case.element.value),
            doc_text(&case.element.annotations),
        );
        let mut properties = Map::new();
        properties.insert(name.clone(), schema);
        Value::Object(
            [
                ("type".to_string(), Value::String("object".to_string())),
                ("properties".to_string(), Value::Object(properties)),
                (
                    "required".to_string(),
                    Value::Array(vec![Value::String(name)]),
                ),
            ]
            .into_iter()
            .collect(),
        )
    }

    fn schema_for_element(
        &self,
        module_path: &[String],
        ty: &hir::ElementSpecTy,
        decl: &hir::Declarator,
    ) -> Value {
        match ty {
            hir::ElementSpecTy::TypeSpec(spec) => self.schema_for_decl(module_path, spec, decl),
            hir::ElementSpecTy::ConstrTypeDcl(constr) => {
                Self::schema_for_constr_type(constr, module_path)
            }
        }
    }

    pub(super) fn schema_for_decl(
        &self,
        module_path: &[String],
        ty: &hir::TypeSpec,
        decl: &hir::Declarator,
    ) -> Value {
        let mut schema = self.schema_for_type(module_path, ty);
        if let hir::Declarator::ArrayDeclarator(array) = decl {
            for len in &array.len {
                schema = array_with_bounds(schema, len);
            }
        }
        schema
    }

    pub(super) fn schema_for_constr_type(
        constr: &hir::ConstrTypeDcl,
        module_path: &[String],
    ) -> Value {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                Self::schema_ref(&scoped_name(module_path, &def.ident))
            }
            hir::ConstrTypeDcl::EnumDcl(def) => {
                Self::schema_ref(&scoped_name(module_path, &def.ident))
            }
            hir::ConstrTypeDcl::UnionDef(def) => {
                Self::schema_ref(&scoped_name(module_path, &def.ident))
            }
            hir::ConstrTypeDcl::BitsetDcl(def) => {
                Self::schema_ref(&scoped_name(module_path, &def.ident))
            }
            hir::ConstrTypeDcl::BitmaskDcl(def) => {
                Self::schema_ref(&scoped_name(module_path, &def.ident))
            }
            hir::ConstrTypeDcl::StructForwardDcl(def) => {
                Self::schema_ref(&scoped_name(module_path, &def.ident))
            }
            hir::ConstrTypeDcl::UnionForwardDcl(def) => {
                Self::schema_ref(&scoped_name(module_path, &def.ident))
            }
        }
    }

    pub(super) fn schema_ref(name: &str) -> Value {
        json!({ "$ref": format!("#/components/schemas/{name}") })
    }
}

fn array_with_bounds(items: Value, len: &hir::PositiveIntConst) -> Value {
    let mut array_schema = json!({
        "type": "array",
        "items": items,
    });
    if let Some(size) = xidl_parser::hir::const_expr_to_i64(&len.0)
        && size >= 0
    {
        array_schema["minItems"] = Value::Number((size as u64).into());
        array_schema["maxItems"] = Value::Number((size as u64).into());
    }
    array_schema
}

pub(super) fn apply_schema_description(mut schema: Value, doc: Option<String>) -> Value {
    let Some(doc) = doc.filter(|value| !value.is_empty()) else {
        return schema;
    };
    if let Value::Object(ref mut map) = schema
        && !map.contains_key("description")
    {
        map.insert("description".to_string(), Value::String(doc));
    }
    schema
}
