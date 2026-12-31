use super::super::model::{SecurityContext, ValueParamContext};
use super::super::types::{
    ClientParamContext, ParamDeclContext, RestNames, RestTsType, RestZodScope,
};
use crate::error::IdlcResult;
use crate::generate::typescript::definition::contexts::TsType;
use crate::generate::typescript::definition::names::{ts_ident, ts_prop_name};
use crate::generate::utils::stream::{RestStreamSupport, validate_rest_stream_target};
use xidl_parser::hir;
use xidl_parser::rest_hir::{
    HttpInputBinding, HttpMultipartPartKind, HttpOperation, HttpOutputBinding, HttpOutputSource,
    HttpRequestBodyShape, HttpResponseBodyShape,
    semantics::{HttpSecurityRequirement, HttpStreamKind},
};

/// The parameter positions that arrive as text: scalar transports always,
/// and the fields of a text-encoded (form) body with them. Exactly these
/// positions coerce; every JSON position stays strict like the Rust target.
pub(super) fn text_inputs(op: &HttpOperation) -> std::collections::BTreeMap<&str, &hir::TypeSpec> {
    let mut inputs = op
        .http
        .request
        .path
        .iter()
        .chain(&op.http.request.query)
        .chain(&op.http.request.header)
        .chain(&op.http.request.cookie)
        .map(|binding| (binding.source_param.as_str(), &binding.ty))
        .collect::<std::collections::BTreeMap<_, _>>();
    let form_body = op
        .http
        .request
        .body
        .content_type
        .as_deref()
        .is_some_and(|ct| ct.eq_ignore_ascii_case("application/x-www-form-urlencoded"));
    if form_body {
        if let HttpRequestBodyShape::Object { fields } = &op.http.request.body.shape {
            for field in fields {
                inputs.insert(field.source_param.as_str(), &field.ty);
            }
        }
    } else if op.http.request.body.is_multipart()
        && let HttpRequestBodyShape::Object { fields } = &op.http.request.body.shape
    {
        for field in fields {
            if matches!(
                field.resolved_multipart_kind(),
                HttpMultipartPartKind::Text | HttpMultipartPartKind::TextList
            ) {
                inputs.insert(field.source_param.as_str(), &field.ty);
            }
        }
    }
    inputs
}

pub(super) fn build_response_fields(
    op: &HttpOperation,
    module_path: &[String],
) -> Vec<ParamDeclContext> {
    let scope = RestZodScope::new(module_path, "models");
    let mut fields = Vec::new();
    if let Some(ty) = &op.signature.return_type {
        fields.push(ParamDeclContext {
            prop: "return".to_string(),
            // The iface file is separate from the model file, so model types are
            // referenced through the `types` namespace import.
            ty: RestNames::client_ts_type(ty, module_path),
            schema: scope.strict(ty, None),
            optional: false,
            doc: Vec::new(),
        });
    }
    for param in &op.signature.params {
        if matches!(
            param.direction,
            xidl_parser::rest_hir::HttpSignatureParamDirection::Out
                | xidl_parser::rest_hir::HttpSignatureParamDirection::InOut
        ) {
            fields.push(ParamDeclContext {
                prop: ts_prop_name(&param.name),
                ty: RestNames::client_ts_type(&param.ty, module_path),
                schema: scope.strict(&param.ty, param.constraints.as_deref()),
                optional: param.is_optional,
                doc: crate::generate::utils::doc::js_doc_lines(param.doc.as_deref()),
            });
        }
    }
    fields
}

pub(super) fn build_client_params(
    op: &HttpOperation,
    module_path: &[String],
    request_name: &Option<String>,
) -> Vec<ClientParamContext> {
    if matches!(op.meta.stream.kind, Some(HttpStreamKind::Client)) {
        return vec![ClientParamContext {
            name: "stream".to_string(),
            key_name: "stream".to_string(),
            ty: build_client_stream_ty(op, module_path, request_name)
                .unwrap_or_else(|| RestTsType::base(TsType::Void)),
        }];
    }
    op.signature
        .params
        .iter()
        .filter(|p| {
            matches!(
                p.direction,
                xidl_parser::rest_hir::HttpSignatureParamDirection::In
                    | xidl_parser::rest_hir::HttpSignatureParamDirection::InOut
            )
        })
        .map(|p| {
            let multipart_kind = op
                .http
                .request
                .body
                .is_multipart()
                .then(|| {
                    if let HttpRequestBodyShape::Object { fields } = &op.http.request.body.shape {
                        fields
                            .iter()
                            .find(|field| field.source_param == p.name)
                            .map(|field| field.resolved_multipart_kind())
                    } else {
                        None
                    }
                })
                .flatten();
            let byte_body = op.http.request.body.shape.byte_parameter() == Some(p.name.as_str())
                || multipart_kind == Some(HttpMultipartPartKind::Binary);
            let base = if byte_body {
                RestTsType::base(TsType::Primitive("Uint8Array".to_string()))
            } else if multipart_kind == Some(HttpMultipartPartKind::BinaryList) {
                RestTsType::base(TsType::Sequence(Box::new(TsType::Primitive(
                    "Uint8Array".to_string(),
                ))))
            } else {
                RestTsType::from_type_spec(&p.ty, module_path)
            };
            let ty = if p.is_optional {
                RestTsType::optional(base)
            } else {
                base
            };
            ClientParamContext {
                name: ts_ident(&p.name),
                key_name: p.name.clone(),
                ty,
            }
        })
        .collect()
}

pub(super) fn build_value_params(bindings: &[HttpInputBinding]) -> Vec<ValueParamContext> {
    bindings
        .iter()
        .map(|b| ValueParamContext {
            item_is_string: ValueParamContext::item_is_string(&b.ty),
            raw_name: b.wire_name.clone(),
            access: ts_ident(&b.source_param),
            key_name: b.source_param.clone(),
            optional: b.optional,
            is_multi: matches!(b.ty, hir::TypeSpec::SequenceType(_)),
        })
        .collect()
}

pub(super) fn build_response_value_params(
    bindings: &[HttpOutputBinding],
    fields: &[ParamDeclContext],
) -> Vec<ValueParamContext> {
    bindings
        .iter()
        .map(|b| {
            let name = match &b.source {
                HttpOutputSource::ReturnValue => "return".to_string(),
                HttpOutputSource::Param { name } => name.clone(),
            };
            ValueParamContext {
                item_is_string: ValueParamContext::item_is_string(&b.ty),
                raw_name: b.wire_name.clone(),
                access: ts_ident(&name),
                optional: fields
                    .iter()
                    .any(|field| field.prop == ts_prop_name(&name) && field.optional),
                key_name: name,
                is_multi: matches!(b.ty, hir::TypeSpec::SequenceType(_)),
            }
        })
        .collect()
}

pub(super) fn build_server_stream_ty(op: &HttpOperation, module_path: &[String]) -> Option<TsType> {
    if let HttpResponseBodyShape::Stream { item_ty, .. } = &op.http.response.body.shape {
        Some(RestNames::client_ts_type(item_ty, module_path))
    } else {
        None
    }
}

pub(super) fn build_client_stream_ty(
    op: &HttpOperation,
    module_path: &[String],
    request_name: &Option<String>,
) -> Option<RestTsType> {
    if let HttpRequestBodyShape::Stream {
        item_ty,
        source_param,
        ..
    } = &op.http.request.body.shape
    {
        let was_flattened = op
            .signature
            .params
            .iter()
            .any(|p| p.name == *source_param && p.is_flatten);

        let is_byte_stream =
            op.http.request.body.content_type.as_deref() == Some("application/octet-stream");
        let item_ty_str = if was_flattened || is_byte_stream {
            RestTsType::from_type_spec(item_ty, module_path)
        } else if let Some(name) = request_name {
            RestTsType::base(TsType::ScopedName(format!(
                "ifaceTypes.{}",
                RestNames::scoped_name(module_path, name)
            )))
        } else {
            RestTsType::base(TsType::Void)
        };
        Some(RestTsType::async_iterable(item_ty_str))
    } else {
        None
    }
}

pub(super) fn build_response_body_mode(op: &HttpOperation) -> &'static str {
    match &op.http.response.body.shape {
        HttpResponseBodyShape::Empty => "none",
        HttpResponseBodyShape::ReturnOnly { .. } => "return",
        HttpResponseBodyShape::SingleValue { .. } => "return",
        HttpResponseBodyShape::Object { .. } => "object",
        HttpResponseBodyShape::Stream { .. } => "return",
    }
}

pub(super) fn validate_stream_support(op: &HttpOperation) -> IdlcResult<()> {
    validate_rest_stream_target(
        op,
        RestStreamSupport {
            target: "typescript-rest",
            supports_bidi: true,
            requires_json_websocket: true,
            supports_raw_upgrade: false,
        },
    )
}

pub(super) fn only_direct_return(op: &HttpOperation) -> bool {
    op.signature.return_type.is_some()
        && op.http.response.header.is_empty()
        && op.http.response.cookie.is_empty()
        && matches!(
            op.http.response.body.shape,
            HttpResponseBodyShape::ReturnOnly { .. }
                | HttpResponseBodyShape::Stream {
                    item_source: HttpOutputSource::ReturnValue,
                    ..
                }
        )
}

pub(super) fn security_contexts(op: &HttpOperation) -> Vec<SecurityContext> {
    op.meta
        .security
        .as_ref()
        .map(|profile| {
            profile
                .requirements
                .iter()
                .map(|value| match value {
                    HttpSecurityRequirement::HttpBasic => SecurityContext {
                        kind: "basic".to_string(),
                        location: None,
                        name: None,
                        realm: op.meta.basic_auth_realm.clone(),
                    },
                    HttpSecurityRequirement::HttpBearer => SecurityContext {
                        kind: "bearer".to_string(),
                        location: None,
                        name: None,
                        realm: None,
                    },
                    HttpSecurityRequirement::ApiKey { location, name } => SecurityContext {
                        kind: "api_key".to_string(),
                        location: Some(format!("{location:?}").to_ascii_lowercase()),
                        name: Some(name.clone()),
                        realm: None,
                    },
                })
                .collect()
        })
        .unwrap_or_default()
}
