mod constraints;
mod unions;

use super::scope::SchemaScope;
use crate::error::IdlcError;
use crate::error::IdlcResult;
use crate::generate::openapi::naming::declarator_name;
use crate::generate::utils::has_annotation;
use crate::openapi::path::{Parameter, ParameterBuilder, ParameterIn};
use crate::openapi::request_body::RequestBody;
use crate::openapi::schema::{
    AllOf, ArrayBuilder, KnownFormat, ObjectBuilder, OneOf, Schema, SchemaFormat, Type,
};
use crate::openapi::{Content, Deprecated, RefOr, Required};
use xidl_parser::hir;
use xidl_parser::rest_hir::semantics::{DeprecatedInfo, deprecated_info};

pub(crate) fn request_body_schema(schema: RefOr<Schema>, content_type: &str) -> RequestBody {
    let mut request_body = RequestBody::new();
    request_body
        .content
        .insert(content_type.to_string(), Content::new(Some(schema)));
    request_body
}

pub(crate) fn array_schema(items: RefOr<Schema>) -> RefOr<Schema> {
    RefOr::T(Schema::from(ArrayBuilder::new().items(items)))
}

pub(crate) fn parameter_schema(
    location: ParameterIn,
    name: &str,
    schema: RefOr<Schema>,
    required: bool,
    description: Option<String>,
) -> Parameter {
    let mut builder = ParameterBuilder::new()
        .name(name)
        .parameter_in(location)
        .required(if required {
            Required::True
        } else {
            Required::False
        })
        .schema(Some(schema));
    if let Some(description) = description {
        builder = builder.description(Some(description));
    }
    builder.build()
}

#[cfg(test)]
pub(crate) fn schema_for_struct(members: &[hir::Member]) -> IdlcResult<RefOr<Schema>> {
    let names = super::scope::SchemaNames::collect(&hir::Specification(Vec::new()));
    let units = super::units::DocumentUnits::default();
    SchemaScope::new(&names, &units, super::scope::ReferenceStyle::Components)
        .schema_for_struct_with_annotations(members, &[])
}

pub(crate) fn apply_schema_description(
    mut schema: RefOr<Schema>,
    doc: Option<&str>,
) -> RefOr<Schema> {
    let Some(doc) = doc.filter(|value| !value.is_empty()) else {
        return schema;
    };
    if matches!(schema, RefOr::Ref(_)) {
        let mut combined = AllOf::new();
        combined.items.push(schema);
        schema = RefOr::T(Schema::from(combined));
    }
    match &mut schema {
        RefOr::T(Schema::Object(object)) => object.description = Some(doc.to_string()),
        RefOr::T(Schema::Array(array)) => array.description = Some(doc.to_string()),
        RefOr::T(Schema::OneOf(one_of)) => one_of.description = Some(doc.to_string()),
        RefOr::T(Schema::AllOf(all_of)) => all_of.description = Some(doc.to_string()),
        _ => {}
    }
    schema
}

pub(crate) fn doc_text(annotations: &[hir::Annotation]) -> Option<String> {
    hir::Annotation::documentation(annotations)
}

pub(crate) fn apply_deprecation_note(
    description: Option<String>,
    deprecated: Option<&DeprecatedInfo>,
) -> Option<String> {
    match (description, deprecated) {
        (Some(text), Some(info)) => Some(format!("{text}\n\n{}", info.note())),
        (text, None) => text,
        (None, Some(info)) => Some(info.note()),
    }
}

/// The `@deprecated` declared on a schema-bearing declaration, as an
/// OpenAPI-facing error when its arguments are malformed.
pub(crate) fn schema_deprecation(
    annotations: &[hir::Annotation],
) -> IdlcResult<Option<DeprecatedInfo>> {
    deprecated_info(annotations).map_err(|reason| IdlcError::rpc(format!("@deprecated: {reason}")))
}

/// Marks this declaration as deprecated without mutating referenced components.
pub(crate) fn apply_deprecation(
    schema: RefOr<Schema>,
    deprecated: Option<&DeprecatedInfo>,
) -> RefOr<Schema> {
    let Some(info) = deprecated else {
        return schema;
    };
    let note = info.note();
    match schema {
        RefOr::T(mut schema) => {
            match &mut schema {
                Schema::Object(object) => {
                    object.deprecated = Some(Deprecated::True);
                    object.description.get_or_insert(note);
                }
                Schema::Array(array) => {
                    array.deprecated = Some(Deprecated::True);
                    array.description.get_or_insert(note);
                }
                Schema::OneOf(one_of) => {
                    one_of.deprecated = Some(Deprecated::True);
                    one_of.description.get_or_insert(note);
                }
                Schema::AllOf(all_of) => {
                    all_of.deprecated = Some(Deprecated::True);
                    all_of.description.get_or_insert(note);
                }
                _ => {}
            }
            RefOr::T(schema)
        }
        RefOr::Ref(reference) => {
            // OpenAPI keeps annotation keywords beside `$ref`, so the flag
            // travels in a single-arm `allOf` wrapper.
            let mut combined = AllOf::new();
            combined.items.push(RefOr::Ref(reference));
            combined.deprecated = Some(Deprecated::True);
            combined.description.get_or_insert(note);
            RefOr::T(Schema::from(combined))
        }
    }
}

fn integer_schema(value: &hir::IntegerType) -> RefOr<Schema> {
    let kind = hir::IntegerKind::from_hir(value);
    let (minimum, maximum) = kind.bounds();
    let object = ObjectBuilder::new()
        .schema_type(Type::Integer)
        .format(Some(SchemaFormat::KnownFormat(match value {
            hir::IntegerType::U64 => KnownFormat::UInt64,
            hir::IntegerType::U32 | hir::IntegerType::I64 => KnownFormat::Int64,
            _ => KnownFormat::Int32,
        })))
        .minimum(Some(minimum as i64))
        .maximum(Some(maximum as u64));
    RefOr::T(Schema::from(object))
}

impl SchemaScope<'_> {
    pub(crate) fn schema_for_struct_with_annotations(
        self,
        members: &[hir::Member],
        container_annotations: &[hir::Annotation],
    ) -> IdlcResult<RefOr<Schema>> {
        let mut object = ObjectBuilder::new().schema_type(Type::Object);
        let mut flattened = Vec::new();
        let mut extra = None;
        for member in members {
            if hir::is_skipped(&member.annotations) {
                continue;
            }
            let flatten = has_annotation(&member.annotations, "flatten");
            let optional = member.is_optional();
            let deprecated = schema_deprecation(&member.annotations)?;
            let doc = apply_deprecation_note(doc_text(&member.annotations), deprecated.as_ref());
            let annotate = |schema| {
                apply_deprecation(
                    apply_schema_description(schema, doc.as_deref()),
                    deprecated.as_ref(),
                )
            };
            for decl in &member.ident {
                if flatten
                    && let hir::TypeSpec::MapType(map) = &member.ty
                    && matches!(decl, hir::Declarator::SimpleDeclarator(_))
                {
                    if extra.is_some() {
                        return Err(IdlcError::rpc("OpenAPI: multiple flattened maps"));
                    }
                    extra = Some(annotate(self.schema_for_type(&map.value)?));
                    continue;
                }
                let schema = annotate(
                    self.schema_for_decl(&member.ty, decl)?
                        .constrained(member.constraints.as_deref())?,
                );
                if flatten {
                    flattened.push(schema);
                    continue;
                }
                let name = hir::effective_wire_name(
                    &declarator_name(decl),
                    &member.annotations,
                    container_annotations,
                );
                object = object.property(name.clone(), schema);
                if !optional {
                    object = object.required(name);
                }
            }
        }
        // A flattened map only constrains keys left over after all named fields.
        if let Some(value) = extra {
            let mut object = object.build();
            object.all_of = flattened;
            object.unevaluated_properties = Some(Box::new(value.into()));
            return Ok(object.into());
        }
        let object = RefOr::T(Schema::from(object));
        Ok(if flattened.is_empty() {
            object
        } else {
            let mut combined = AllOf::new();
            combined.items.push(object);
            combined.items.extend(flattened);
            RefOr::T(Schema::from(combined))
        })
    }

    /// Combines a struct's own object schema with its base struct references.
    ///
    /// Struct inheritance is flattened on the wire, so the resulting schema is
    /// the intersection of the base schema and the struct's own fields.
    pub(crate) fn with_base_schemas(
        self,
        mut object: RefOr<Schema>,
        parents: &[hir::ScopedName],
    ) -> IdlcResult<RefOr<Schema>> {
        if parents.is_empty() {
            return Ok(object);
        }
        let bases = parents
            .iter()
            .map(|parent| self.schema_reference(parent))
            .collect::<IdlcResult<Vec<_>>>()?;
        // Inherited fields also count as evaluated at the map's boundary.
        if let RefOr::T(Schema::Object(fields)) = &mut object
            && fields.unevaluated_properties.is_some()
        {
            fields.all_of.extend(bases);
            return Ok(object);
        }
        let mut combined = AllOf::new();
        combined.items.push(object);
        combined.items.extend(bases);
        Ok(RefOr::T(Schema::from(combined)))
    }

    fn schema_for_element(
        self,
        ty: &hir::ElementSpecTy,
        decl: &hir::Declarator,
    ) -> IdlcResult<RefOr<Schema>> {
        match ty {
            hir::ElementSpecTy::TypeSpec(spec) => self.schema_for_decl(spec, decl),
            hir::ElementSpecTy::ConstrTypeDcl(constr) => Ok(self.schema_for_constr_type(constr)),
        }
    }

    fn schema_for_decl(
        self,
        ty: &hir::TypeSpec,
        decl: &hir::Declarator,
    ) -> IdlcResult<RefOr<Schema>> {
        Ok(Self::apply_declarator(self.schema_for_type(ty)?, decl))
    }

    /// Applies fixed-array dimensions with the first declaration dimension outermost.
    pub(super) fn apply_declarator(
        mut schema: RefOr<Schema>,
        decl: &hir::Declarator,
    ) -> RefOr<Schema> {
        if let hir::Declarator::ArrayDeclarator(array) = decl {
            for len in array.len.iter().rev() {
                let mut array_schema = ArrayBuilder::new().items(schema);
                if let Some(size) =
                    xidl_parser::hir::const_expr_to_i64(&len.0).filter(|size| *size >= 0)
                {
                    let size = size as usize;
                    array_schema = array_schema.min_items(Some(size)).max_items(Some(size));
                }
                schema = RefOr::T(Schema::from(array_schema));
            }
        }
        schema
    }

    pub(crate) fn schema_for_type(self, ty: &hir::TypeSpec) -> IdlcResult<RefOr<Schema>> {
        Ok(match ty {
            hir::TypeSpec::IntegerType(value) => integer_schema(value),
            hir::TypeSpec::FloatingPtType | hir::TypeSpec::FixedPtType(_) => {
                RefOr::T(Schema::from(
                    ObjectBuilder::new()
                        .schema_type(Type::Number)
                        .format(Some(SchemaFormat::KnownFormat(KnownFormat::Double))),
                ))
            }
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => RefOr::T(Schema::from(
                ObjectBuilder::new()
                    .schema_type(Type::String)
                    .min_length(Some(1))
                    .max_length(Some(1))
                    .pattern(Some(r"^[^\uD800-\uDFFF]$")),
            )),
            hir::TypeSpec::StringType(value) => Self::string_schema(value.bound.as_ref()),
            hir::TypeSpec::WideStringType(value) => Self::string_schema(value.bound.as_ref()),
            hir::TypeSpec::Boolean => RefOr::T(Schema::from(
                ObjectBuilder::new().schema_type(Type::Boolean),
            )),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                RefOr::T(Schema::from(ObjectBuilder::new()))
            }
            hir::TypeSpec::ScopedName(value) => self.schema_reference(value)?,
            hir::TypeSpec::SequenceType(seq) => {
                let mut schema = ArrayBuilder::new().items(self.schema_for_type(&seq.ty)?);
                if let Some(size) = seq
                    .len
                    .as_ref()
                    .and_then(|len| xidl_parser::hir::const_expr_to_i64(&len.0))
                    .filter(|size| *size >= 0)
                {
                    let size = size as usize;
                    schema = schema.max_items(Some(size));
                }
                RefOr::T(Schema::from(schema))
            }
            hir::TypeSpec::MapType(map) => {
                let schema = ObjectBuilder::new()
                    .schema_type(Type::Object)
                    .additional_properties(Some(self.schema_for_type(&map.value)?))
                    .max_properties(
                        map.len
                            .as_ref()
                            .and_then(|bound| hir::const_expr_to_i64(&bound.0))
                            .map(|bound| bound as usize),
                    );
                RefOr::T(Schema::from(schema))
            }
            hir::TypeSpec::TemplateType(_) => {
                RefOr::T(Schema::from(ObjectBuilder::new().schema_type(Type::Object)))
            }
        })
    }

    fn string_schema(bound: Option<&hir::PositiveIntConst>) -> RefOr<Schema> {
        let mut schema = ObjectBuilder::new().schema_type(Type::String);
        if let Some(size) = bound
            .and_then(|bound| hir::const_expr_to_i64(&bound.0))
            .filter(|size| *size >= 0)
        {
            schema = schema.max_length(Some(size as usize));
        }
        RefOr::T(Schema::from(schema))
    }

    pub(crate) fn schema_for_constr_type(self, constr: &hir::ConstrTypeDcl) -> RefOr<Schema> {
        let ident = match constr {
            hir::ConstrTypeDcl::StructDcl(def) => &def.ident,
            hir::ConstrTypeDcl::EnumDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionDef(def) => &def.ident,
            hir::ConstrTypeDcl::BitsetDcl(def) => &def.ident,
            hir::ConstrTypeDcl::BitmaskDcl(def) => &def.ident,
            hir::ConstrTypeDcl::StructForwardDcl(def) => &def.ident,
            hir::ConstrTypeDcl::UnionForwardDcl(def) => &def.ident,
        };
        self.schema_ref(ident)
    }
}
