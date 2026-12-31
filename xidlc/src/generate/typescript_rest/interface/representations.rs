use super::super::model::TsRepresentationContext;
use super::super::types::{ParamDeclContext, RestNames, RestZodSchema, RestZodScope};
use crate::generate::typescript::definition::contexts::{FieldTypeContext, TsType};
use crate::generate::typescript::definition::names::ts_prop_name;
use xidl_parser::rest_hir::HttpOperation;

impl TsRepresentationContext {
    pub(super) fn for_operation(op: &HttpOperation, module_path: &[String]) -> Vec<Self> {
        op.http
            .response
            .representations
            .iter()
            .map(|repr| TsRepresentationContext {
                kind: repr.content_type.idl_name().to_string(),
                content_type: repr.content_type.as_str().to_string(),
                value_ty: RestNames::client_ts_type(&repr.ty, module_path),
                schema: if repr.is_byte {
                    RestZodSchema::byte_buffer(match &repr.ty {
                        xidl_parser::hir::TypeSpec::SequenceType(sequence) => sequence
                            .len
                            .as_ref()
                            .and_then(|bound| xidl_parser::hir::const_expr_to_i64(&bound.0)),
                        _ => None,
                    })
                } else {
                    RestZodScope::new(module_path, "ifaceSchemas.models").strict(&repr.ty, None)
                },
                is_byte: repr.is_byte,
            })
            .collect()
    }
    pub(super) fn response_type(
        op: &HttpOperation,
        representations: &[Self],
        module_path: &[String],
        response_fields: &[ParamDeclContext],
    ) -> Option<TsType> {
        (!representations.is_empty()).then(|| {
            let metadata_fields: Vec<FieldTypeContext> = op
                .http
                .response
                .header
                .iter()
                .chain(&op.http.response.cookie)
                .filter_map(|binding| match &binding.source {
                    xidl_parser::rest_hir::HttpOutputSource::Param { name } => {
                        Some(FieldTypeContext {
                            prop: name.clone(),
                            ty: RestNames::client_ts_type(&binding.ty, module_path),
                            optional: response_fields
                                .iter()
                                .any(|field| field.prop == ts_prop_name(name) && field.optional),
                            doc: Vec::new(),
                        })
                    }
                    xidl_parser::rest_hir::HttpOutputSource::ReturnValue => None,
                })
                .collect();
            TsType::Union(
                representations
                    .iter()
                    .map(|repr| {
                        let mut fields = vec![
                            FieldTypeContext {
                                prop: "kind".to_string(),
                                ty: TsType::Primitive(format!("\"{}\"", repr.kind)),
                                optional: false,
                                doc: Vec::new(),
                            },
                            FieldTypeContext {
                                prop: "value".to_string(),
                                ty: if repr.is_byte {
                                    TsType::Primitive("Uint8Array".to_string())
                                } else {
                                    repr.value_ty.clone()
                                },
                                optional: false,
                                doc: Vec::new(),
                            },
                        ];
                        fields.extend(metadata_fields.iter().cloned());
                        TsType::InlineStruct(fields)
                    })
                    .collect(),
            )
        })
    }
}
