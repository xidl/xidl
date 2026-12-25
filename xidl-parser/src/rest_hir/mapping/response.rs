use super::super::semantics::{HttpStreamConfig, HttpStreamKind};
use super::super::*;
use super::utils::*;
use crate::hir;

pub(super) struct ResponseMappingInput<'a> {
    pub(super) method: HttpMethod,
    pub(super) status: Option<u16>,
    pub(super) stream: &'a HttpStreamConfig,
    pub(super) content_type: Option<&'a str>,
    pub(super) params: &'a [HttpParam],
    pub(super) return_type: &'a Option<hir::TypeSpec>,
}

pub(super) fn build_response_mapping(input: ResponseMappingInput<'_>) -> HttpResponseMapping {
    let ResponseMappingInput {
        method,
        status,
        stream,
        content_type,
        params,
        return_type,
    } = input;
    let mut header = Vec::new();
    let mut cookie = Vec::new();
    let mut body_outputs = Vec::new();

    for param in params {
        let binding = HttpOutputBinding {
            source: HttpOutputSource::Param {
                name: param.name.clone(),
            },
            wire_name: param.wire_name.clone(),
            ty: param.ty.clone(),
        };
        match param.kind {
            HttpParamKind::Header => header.push(binding),
            HttpParamKind::Cookie => cookie.push(binding),
            HttpParamKind::Body => body_outputs.push(param),
            _ => {}
        }
    }

    let is_stream = matches!(
        stream.kind,
        Some(HttpStreamKind::Server | HttpStreamKind::Bidi)
    );
    let body_shape = if is_stream {
        if let Some(ty) = return_type {
            let codec = if is_byte_sequence(ty) {
                HttpStreamPayloadCodec::Bytes
            } else {
                map_stream_codec(stream.codec)
            };
            HttpResponseBodyShape::Stream {
                item_source: HttpOutputSource::ReturnValue,
                item_ty: ty.clone(),
                codec,
            }
        } else if let Some(param) = body_outputs.first() {
            let codec = if body_outputs.len() == 1 && is_byte_sequence(&param.ty) {
                HttpStreamPayloadCodec::Bytes
            } else {
                map_stream_codec(stream.codec)
            };
            HttpResponseBodyShape::Stream {
                item_source: HttpOutputSource::Param {
                    name: param.name.clone(),
                },
                item_ty: param.ty.clone(),
                codec,
            }
        } else {
            HttpResponseBodyShape::Empty
        }
    } else if return_type.is_none() && body_outputs.is_empty() {
        HttpResponseBodyShape::Empty
    } else if body_outputs.is_empty()
        && let Some(return_type) = return_type
    {
        HttpResponseBodyShape::ReturnOnly {
            ty: return_type.clone(),
        }
    } else if return_type.is_none() && body_outputs.len() == 1 {
        HttpResponseBodyShape::SingleValue {
            source: HttpOutputSource::Param {
                name: body_outputs[0].name.clone(),
            },
            ty: body_outputs[0].ty.clone(),
        }
    } else {
        let mut fields = Vec::new();
        if let Some(ty) = return_type {
            fields.push(HttpResponseBodyField {
                source: HttpOutputSource::ReturnValue,
                field_name: "return".to_string(),
                ty: ty.clone(),
            });
        }
        for p in body_outputs {
            fields.push(HttpResponseBodyField {
                source: HttpOutputSource::Param {
                    name: p.name.clone(),
                },
                field_name: p.wire_name.clone(),
                ty: p.ty.clone(),
            });
        }
        HttpResponseBodyShape::Object { fields }
    };

    let (final_content_type, final_codec) =
        if is_stream && !matches!(body_shape, HttpResponseBodyShape::Empty) {
            let ct = match &body_shape {
                HttpResponseBodyShape::Stream {
                    codec: HttpStreamPayloadCodec::Bytes,
                    ..
                } => xidl_http::MIME_OCTET_STREAM,
                HttpResponseBodyShape::Stream {
                    codec: HttpStreamPayloadCodec::Ndjson,
                    ..
                } => xidl_http::MIME_NDJSON,
                HttpResponseBodyShape::Stream {
                    codec: HttpStreamPayloadCodec::Sse,
                    ..
                } => xidl_http::MIME_EVENT_STREAM,
                _ => unreachable!(),
            };
            (Some(ct.to_string()), map_body_codec(ct))
        } else if matches!(body_shape, HttpResponseBodyShape::Empty) {
            (None, None)
        } else {
            let ct = content_type.map(|s| s.to_string()).unwrap_or_else(|| {
                if is_composite_response_body(&body_shape) {
                    xidl_http::MIME_JSON.to_string()
                } else {
                    xidl_http::MIME_TEXT_PLAIN.to_string()
                }
            });
            (Some(ct.clone()), map_body_codec(&ct))
        };

    let status = status.unwrap_or_else(|| {
        if method != HttpMethod::Head && matches!(body_shape, HttpResponseBodyShape::Empty) {
            204
        } else {
            200
        }
    });

    HttpResponseMapping {
        representations: Vec::new(),
        header,
        cookie,
        body: HttpResponseBodyMapping {
            content_type: final_content_type,
            content_type_explicit: content_type.is_some(),
            codec: final_codec,
            shape: body_shape,
        },
        status: status.to_string(),
    }
}
