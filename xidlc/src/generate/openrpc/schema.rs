use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use xidl_parser::hir;

use super::annotations::OpenRpcAnnotations;
use super::context::OpenRpcContext;
use crate::generate::utils::union_wire::UnionWire;
use crate::generate::utils::{declarator_name, dotted_scoped_name as scoped_name, has_annotation};

#[derive(Default)]
struct StructAccumulator {
    properties: Map<String, Value>,
    required: Vec<String>,
    external_parents: Vec<Value>,
    visiting: BTreeSet<String>,
}

impl StructAccumulator {
    fn insert_property(&mut self, name: String, schema: Value, is_required: bool) {
        self.properties.insert(name.clone(), schema);
        if is_required && !self.required.contains(&name) {
            self.required.push(name);
        }
    }

    fn finish(self) -> Value {
        let mut own = json!({
            "type": "object",
            "properties": self.properties,
        });
        if !self.required.is_empty() {
            own["required"] = Value::Array(self.required.into_iter().map(Value::String).collect());
        }
        if self.external_parents.is_empty() {
            return own;
        }
        let mut all_of = self.external_parents;
        all_of.push(own);
        json!({ "allOf": all_of })
    }
}

impl OpenRpcContext {
    pub(super) fn schema_for_members(
        &self,
        module_path: &[String],
        members: &[hir::Member],
        container_annotations: &[hir::Annotation],
    ) -> Value {
        let mut acc = StructAccumulator::default();
        self.append_members(module_path, members, container_annotations, &mut acc);
        acc.finish()
    }

    pub(super) fn schema_for_struct_def(
        &self,
        module_path: &[String],
        def: &hir::StructDcl,
    ) -> Value {
        let mut acc = StructAccumulator::default();
        acc.visiting
            .insert(Self::canonical_key(module_path, &def.ident));
        self.collect_inherited_and_own(module_path, def, &mut acc);
        acc.finish()
    }

    fn collect_inherited_and_own(
        &self,
        module_path: &[String],
        def: &hir::StructDcl,
        acc: &mut StructAccumulator,
    ) {
        if def.parent.is_empty() && !def.inherited.is_empty() {
            self.append_members(module_path, &def.inherited, &def.annotations, acc);
        } else {
            for parent in &def.parent {
                if let Some((canonical, parent_entry)) =
                    self.lookup_local_struct(module_path, parent)
                {
                    if acc.visiting.insert(canonical.clone()) {
                        self.collect_inherited_and_own(
                            &parent_entry.module_path,
                            &parent_entry.def,
                            acc,
                        );
                        acc.visiting.remove(&canonical);
                    } else {
                        acc.external_parents
                            .push(Self::schema_ref(&canonical.replace("::", ".")));
                    }
                } else {
                    acc.external_parents.push(Self::schema_ref(
                        &self.resolve_scoped_name(module_path, parent),
                    ));
                }
            }
        }
        self.append_members(module_path, &def.member, &def.annotations, acc);
    }

    fn append_members(
        &self,
        module_path: &[String],
        members: &[hir::Member],
        container_annotations: &[hir::Annotation],
        acc: &mut StructAccumulator,
    ) {
        for member in members {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let doc = OpenRpcAnnotations::doc_text(&member.annotations);
            let deprecated = OpenRpcAnnotations::deprecated_info(&member.annotations);
            let is_required = !member.is_optional();
            for decl in &member.ident {
                let wire_name = hir::effective_wire_name(
                    declarator_name(decl),
                    &member.annotations,
                    container_annotations,
                );
                let schema = OpenRpcAnnotations::apply_doc_and_deprecation(
                    self.schema_for_decl(module_path, &member.ty, decl),
                    doc.clone(),
                    deprecated.as_ref(),
                );
                acc.insert_property(wire_name, schema, is_required);
            }
        }
    }

    pub(super) fn schema_for_union(&self, module_path: &[String], def: &hir::UnionDef) -> Value {
        if def.case.is_empty() {
            return json!({ "type": "object" });
        }
        let is_http = has_annotation(&def.annotations, "http");
        let discriminator = def.discriminator();
        let variants = def
            .case
            .iter()
            .map(|case| {
                self.union_variant_schema(module_path, case, (is_http, discriminator.as_deref()))
            })
            .collect::<Vec<_>>();
        json!({ "oneOf": variants })
    }

    fn union_variant_schema(
        &self,
        module_path: &[String],
        case: &hir::Case,
        mode: (bool, Option<&str>),
    ) -> Value {
        let (is_http, discriminator) = mode;
        let name = declarator_name(&case.element.value).to_string();
        let deprecated = OpenRpcAnnotations::deprecated_info(&case.element.annotations);
        let payload = OpenRpcAnnotations::apply_doc_and_deprecation(
            self.schema_for_element(module_path, &case.element.ty, &case.element.value),
            OpenRpcAnnotations::doc_text(&case.element.annotations),
            deprecated.as_ref(),
        );

        if is_http {
            let mut properties = Map::new();
            properties.insert(name.clone(), payload);
            return json!({
                "type": "object",
                "properties": properties,
                "required": [name],
            });
        }

        let tags: Vec<Value> = UnionWire::tags(case)
            .into_iter()
            .map(Value::String)
            .collect();
        let tag_schema = json!({
            "type": "string",
            "enum": tags,
        });

        if let Some(disc_field) = discriminator {
            let mut disc_props = Map::new();
            disc_props.insert(disc_field.to_string(), tag_schema);
            let selector = json!({
                "type": "object",
                "properties": disc_props,
                "required": [disc_field],
            });
            return json!({
                "allOf": [payload, selector],
            });
        }

        let mut properties = Map::new();
        properties.insert("tag".to_string(), tag_schema);
        if name != "tag" && name != "data" {
            properties.insert(name, payload.clone());
        }
        properties.insert("data".to_string(), payload);
        json!({
            "type": "object",
            "properties": properties,
            "required": ["tag", "data"],
        })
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
                let base = Self::schema_for_constr_type(constr, module_path);
                Self::apply_array_declarator(base, decl)
            }
        }
    }

    pub(super) fn schema_for_decl(
        &self,
        module_path: &[String],
        ty: &hir::TypeSpec,
        decl: &hir::Declarator,
    ) -> Value {
        let base = self.schema_for_type(module_path, ty);
        Self::apply_array_declarator(base, decl)
    }

    pub(super) fn apply_array_declarator(mut schema: Value, decl: &hir::Declarator) -> Value {
        if let hir::Declarator::ArrayDeclarator(array) = decl {
            for len in array.len.iter().rev() {
                schema = Self::fixed_array_schema(schema, len);
            }
        }
        schema
    }

    fn fixed_array_schema(items: Value, len: &hir::PositiveIntConst) -> Value {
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

    pub(super) fn schema_for_constr_type(
        constr: &hir::ConstrTypeDcl,
        module_path: &[String],
    ) -> Value {
        let ident = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => &def.ident,
            hir::ConstrTypeDcl::EnumDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionDef(def) => &def.ident,
            hir::ConstrTypeDcl::BitsetDcl(def) => &def.ident,
            hir::ConstrTypeDcl::BitmaskDcl(def) => &def.ident,
            hir::ConstrTypeDcl::StructForwardDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionForwardDcl(def) => &def.ident,
        };
        Self::schema_ref(&scoped_name(module_path, ident))
    }

    pub(super) fn schema_ref(name: &str) -> Value {
        json!({ "$ref": format!("#/components/schemas/{name}") })
    }
}
