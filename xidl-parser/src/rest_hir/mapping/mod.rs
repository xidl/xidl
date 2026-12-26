use super::semantics::{HttpStreamConfig, HttpStreamKind, StatusSite};
use super::*;
use crate::hir::{self, ParamAttribute, ParamDirection};

mod response;
#[cfg(test)]
mod tests;
mod utils;
use response::{ResponseMappingInput, build_response_mapping};
use utils::*;

/// Builds signature metadata using the same explicit bindings as HTTP projection.
pub fn build_operation_signature(op: &hir::OpDcl) -> Result<HttpOperationSignature, String> {
    let params = op
        .parameter
        .as_ref()
        .map(|value| value.0.as_slice())
        .unwrap_or(&[]);

    let sig_params = params
        .iter()
        .map(|param| {
            let direction = match ParamAttribute::direction(param.attr.as_ref()) {
                ParamDirection::In => HttpSignatureParamDirection::In,
                ParamDirection::Out => HttpSignatureParamDirection::Out,
                ParamDirection::InOut => HttpSignatureParamDirection::InOut,
            };

            let deprecated = super::semantics::deprecated_info(&param.annotations)
                .map_err(|reason| format!("parameter '{}': {reason}", param.declarator.0))?;
            Ok(HttpSignatureParam {
                doc: hir::Annotation::documentation(&param.annotations),
                name: param.declarator.0.clone(),
                ty: param.ty.clone(),
                direction,
                is_optional: super::semantics::has_optional_annotation(&param.annotations),
                is_flatten: super::semantics::has_annotation(&param.annotations, "flatten"),
                annotations: get_signature_annotations(param)?,
                constraints: param.constraints.clone(),
                deprecated,
            })
        })
        .collect::<RestHirResult<_>>()?;

    Ok(HttpOperationSignature {
        params: sig_params,
        return_type: match &op.ty {
            hir::OpTypeSpec::Void => None,
            hir::OpTypeSpec::TypeSpec(ty) => Some(ty.clone()),
        },
    })
}

fn get_signature_annotations(
    param: &hir::ParamDcl,
) -> RestHirResult<Vec<HttpSignatureParamAnnotation>> {
    let mut sig_annos = Vec::new();
    if super::semantics::has_optional_annotation(&param.annotations) {
        sig_annos.push(HttpSignatureParamAnnotation::Optional);
    }
    if super::semantics::has_annotation(&param.annotations, "flatten") {
        sig_annos.push(HttpSignatureParamAnnotation::Flatten);
    }
    if super::semantics::has_annotation(&param.annotations, "body") {
        sig_annos.push(HttpSignatureParamAnnotation::Body);
    }

    if let Some(binding) =
        super::semantics::SourceBinding::read(&param.annotations, &param.declarator.0)?
    {
        let name = binding.wire_name(&param.declarator.0, &param.annotations, &[]);
        match binding.source {
            HttpParamKind::Path => sig_annos.push(HttpSignatureParamAnnotation::Path { name }),
            HttpParamKind::Query => sig_annos.push(HttpSignatureParamAnnotation::Query { name }),
            HttpParamKind::Header => sig_annos.push(HttpSignatureParamAnnotation::Header { name }),
            HttpParamKind::Cookie => sig_annos.push(HttpSignatureParamAnnotation::Cookie { name }),
            HttpParamKind::Body => {}
        }
    }
    Ok(sig_annos)
}

/// Returns true iff `ty` is `sequence<octet>`, indicating a raw byte buffer
/// that should be streamed without framing.
pub fn is_byte_sequence(ty: &hir::TypeSpec) -> bool {
    matches!(
        ty,
        hir::TypeSpec::SequenceType(seq)
            if matches!(*seq.ty, hir::TypeSpec::IntegerType(hir::IntegerType::Octet))
    )
}

/// Inputs shared by request and response HTTP mapping assembly.
pub struct HttpMappingInput<'a> {
    /// HTTP method selected by the operation.
    pub method: HttpMethod,
    /// Stream transport configuration.
    pub stream: &'a HttpStreamConfig,
    /// Explicit request media type.
    pub request_content_type: Option<&'a str>,
    /// Explicit response media type.
    pub response_content_type: Option<&'a str>,
    /// Input parameters in declaration order.
    pub request_params: &'a [HttpParam],
    /// Output parameters in declaration order.
    pub response_params: &'a [HttpParam],
    /// Declared return type, when the operation is not void.
    pub return_type: &'a Option<hir::TypeSpec>,
}

/// Builds the concrete HTTP request and response mapping for one operation.
pub fn build_http_mapping(input: HttpMappingInput<'_>) -> HttpOperationHttpMapping {
    input.build(None)
}

impl HttpMappingInput<'_> {
    pub(super) fn for_operation(
        self,
        op: &hir::OpDcl,
        upgrade: bool,
    ) -> RestHirResult<HttpOperationHttpMapping> {
        let Some(status) = StatusSite::Operation.read(&op.annotations, &op.ident)? else {
            return Ok(self.build(None));
        };
        let ident = &op.ident;
        if upgrade || self.stream.kind == Some(HttpStreamKind::Bidi) {
            return Err(format!(
                "operation '{ident}': @http success status cannot replace an upgrade handshake"
            ));
        }
        if self.method == HttpMethod::Head && status != 200 {
            return Err(format!(
                "operation '{ident}': HEAD requires HTTP 200, got {status}"
            ));
        }
        let server_stream = self.stream.kind == Some(HttpStreamKind::Server);
        let mapping = self.build(Some(status));
        if matches!(status, 204 | 205)
            && (server_stream
                || !matches!(mapping.response.body.shape, HttpResponseBodyShape::Empty))
        {
            return Err(format!(
                "operation '{ident}': HTTP {status} cannot carry a response body"
            ));
        }
        Ok(mapping)
    }

    fn build(self, status: Option<u16>) -> HttpOperationHttpMapping {
        let HttpMappingInput {
            method,
            stream,
            request_content_type,
            response_content_type,
            request_params,
            response_params,
            return_type,
        } = self;
        HttpOperationHttpMapping {
            request: build_request_mapping(stream, request_content_type, request_params),
            response: build_response_mapping(ResponseMappingInput {
                method,
                status,
                stream,
                content_type: response_content_type,
                params: response_params,
                return_type,
            }),
        }
    }
}

fn build_request_mapping(
    stream: &HttpStreamConfig,
    content_type: Option<&str>,
    params: &[HttpParam],
) -> HttpRequestMapping {
    let mut path = Vec::new();
    let mut query = Vec::new();
    let mut header = Vec::new();
    let mut cookie = Vec::new();
    let mut body_params = Vec::new();

    for param in params {
        let binding = HttpInputBinding {
            source_param: param.name.clone(),
            wire_name: param.wire_name.clone(),
            ty: param.ty.clone(),
            optional: param.optional,
        };
        match param.kind {
            HttpParamKind::Path => path.push(binding),
            HttpParamKind::Query => query.push(binding),
            HttpParamKind::Header => header.push(binding),
            HttpParamKind::Cookie => cookie.push(binding),
            HttpParamKind::Body => body_params.push(param),
        }
    }

    let is_stream = matches!(
        stream.kind,
        Some(HttpStreamKind::Client | HttpStreamKind::Bidi)
    );
    let is_multipart = content_type.is_some_and(|ct| {
        xidl_http::canonical_media_type(ct) == xidl_http::MIME_MULTIPART_FORM_DATA
    });
    let body_shape = if is_stream {
        // Stream
        if let Some(param) = body_params.first() {
            let codec = if body_params.len() == 1 && is_byte_sequence(&param.ty) {
                HttpStreamPayloadCodec::Bytes
            } else {
                map_stream_codec(stream.codec)
            };
            HttpRequestBodyShape::Stream {
                source_param: param.name.clone(),
                wire_name: param.wire_name.clone(),
                item_ty: param.ty.clone(),
                codec,
            }
        } else {
            HttpRequestBodyShape::Empty
        }
    } else if body_params.is_empty() {
        HttpRequestBodyShape::Empty
    } else if body_params.len() == 1 && !is_multipart {
        HttpRequestBodyShape::SingleValue {
            source_param: body_params[0].name.clone(),
            wire_name: body_params[0].wire_name.clone(),
            flatten: body_params[0].flatten,
            ty: body_params[0].ty.clone(),
        }
    } else {
        HttpRequestBodyShape::Object {
            fields: body_params
                .iter()
                .map(|p| HttpRequestBodyField {
                    source_param: p.name.clone(),
                    field_name: p.wire_name.clone(),
                    ty: p.ty.clone(),
                    optional: p.optional,
                    flatten: p.flatten,
                    multipart_kind: is_multipart.then(|| HttpMultipartPartKind::classify(&p.ty)),
                })
                .collect(),
        }
    };

    let (final_content_type, final_codec) = if is_stream
        && !matches!(body_shape, HttpRequestBodyShape::Empty)
    {
        let ct = match &body_shape {
            HttpRequestBodyShape::Stream {
                codec: HttpStreamPayloadCodec::Bytes,
                ..
            } => xidl_http::MIME_OCTET_STREAM,
            HttpRequestBodyShape::Stream {
                codec: HttpStreamPayloadCodec::Ndjson,
                ..
            } => xidl_http::MIME_NDJSON,
            HttpRequestBodyShape::Stream {
                codec: HttpStreamPayloadCodec::Sse,
                ..
            } => xidl_http::MIME_EVENT_STREAM,
            _ => unreachable!(),
        };
        (Some(ct.to_string()), map_body_codec(ct))
    } else if matches!(body_shape, HttpRequestBodyShape::Empty) {
        (None, None)
    } else if matches!(&body_shape, HttpRequestBodyShape::SingleValue { ty, .. } if is_byte_sequence(ty))
    {
        // A lone `sequence<octet>` body travels as raw bytes; senders may
        // still declare the payload's media type explicitly.
        (
            Some(xidl_http::MIME_OCTET_STREAM.to_string()),
            map_body_codec(xidl_http::MIME_OCTET_STREAM),
        )
    } else {
        let ct = content_type.map(|s| s.to_string()).unwrap_or_else(|| {
            if is_composite_request_body(&body_shape) {
                xidl_http::MIME_JSON.to_string()
            } else {
                xidl_http::MIME_TEXT_PLAIN.to_string()
            }
        });
        (Some(ct.clone()), map_body_codec(&ct))
    };

    HttpRequestMapping {
        path,
        query,
        header,
        cookie,
        body: HttpRequestBodyMapping {
            content_type: final_content_type,
            content_type_explicit: content_type.is_some(),
            codec: final_codec,
            shape: body_shape,
        },
    }
}
