use super::naming::{openapi_path_template, operation_id};
use super::schema::{
    ParameterSpec, apply_deprecation, apply_deprecation_note, apply_schema_description,
    array_schema, request_body_schema,
};
use super::scope::SchemaScope;
use super::security::openapi_security_requirement;
use crate::error::IdlcResult;
use crate::generate::utils::stream::{RestStreamSupport, validate_rest_stream_target};
use crate::openapi::path::{Parameter, ParameterIn};
use crate::openapi::request_body::RequestBody;
use crate::openapi::schema::{ObjectBuilder, Schema, Type};
use crate::openapi::{Deprecated, RefOr, security::SecurityRequirement};
use xidl_parser::rest_hir::{
    HttpException, HttpMethod, HttpMultipartPartKind, HttpOperation, HttpOutputSource,
    HttpParamKind, HttpRequestBodyShape, HttpResponseBodyShape,
    semantics::{HttpSecurityRequirement, HttpStreamKind},
};

pub(crate) struct MethodInfo {
    pub(crate) http_method: HttpMethod,
    pub(crate) paths: Vec<String>,
    pub(crate) operation_id: String,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) request_body: Option<RequestBody>,
    pub(crate) request_stream_item_schema: Option<RefOr<Schema>>,
    pub(crate) response_status: String,
    pub(crate) response_headers: Vec<(String, RefOr<Schema>)>,
    /// The module's fixed version header, shared by every response status.
    pub(crate) version_response_header: Option<(String, RefOr<Schema>)>,
    pub(crate) response_schema: Option<RefOr<Schema>>,
    pub(crate) response_stream_item_schema: Option<RefOr<Schema>>,
    pub(crate) summary: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) deprecated: bool,
    pub(crate) security_requirements: Option<Vec<HttpSecurityRequirement>>,
    pub(crate) security: Option<Vec<SecurityRequirement>>,
    pub(crate) response_content_type: String,
    pub(crate) tag: String,
    pub(crate) is_websocket: bool,
    pub(crate) websocket_subprotocol: Option<String>,
    /// `raises(...)` exceptions projected as typed error responses.
    pub(crate) raises: Vec<ExceptionResponseInfo>,
    /// `@http` union representations for the success response.
    pub(crate) representations: Vec<RepresentationInfo>,
}

/// One negotiated success representation of an `@http` union response.
pub(crate) struct RepresentationInfo {
    pub(crate) content_type: String,
    pub(crate) schema: RefOr<Schema>,
}

/// One declared exception rendered as an OpenAPI response.
pub(crate) struct ExceptionResponseInfo {
    pub(crate) status: String,
    pub(crate) description: String,
    /// Response headers: `(wire_name, schema)` from `@header` members.
    pub(crate) headers: Vec<(String, RefOr<Schema>)>,
    /// `$ref` to the exception schema when it has body members.
    pub(crate) schema: Option<RefOr<Schema>>,
}

pub(crate) fn render_http_operation(
    op: &HttpOperation,
    scope: SchemaScope<'_>,
    interface_name: &str,
    exceptions: &[HttpException],
) -> IdlcResult<MethodInfo> {
    validate_stream_contract(op)?;

    let parameter = |name: &str| op.signature.params.iter().find(|param| param.name == name);
    let describe = |name: &str, schema: RefOr<Schema>| -> IdlcResult<_> {
        let Some(param) = parameter(name) else {
            return Ok(schema);
        };
        let schema = schema.constrained(param.constraints.as_deref())?;
        if param.doc.is_none() {
            return Ok(schema);
        }
        let deprecated = param.deprecated.as_ref();
        let doc = apply_deprecation_note(param.doc.clone(), deprecated);
        Ok(apply_deprecation(
            apply_schema_description(schema, doc.as_deref()),
            deprecated,
        ))
    };
    let describe_output = |source: &HttpOutputSource, schema| match source {
        HttpOutputSource::ReturnValue => Ok(schema),
        HttpOutputSource::Param { name } => describe(name, schema),
    };
    let mut parameters = Vec::new();
    let request = &op.http.request;
    let bindings = [
        (ParameterIn::Path, HttpParamKind::Path, &request.path),
        (ParameterIn::Query, HttpParamKind::Query, &request.query),
        (ParameterIn::Header, HttpParamKind::Header, &request.header),
        (ParameterIn::Cookie, HttpParamKind::Cookie, &request.cookie),
    ];
    for (location, kind, bound) in bindings {
        for binding in bound {
            let param = parameter(&binding.source_param);
            let deprecated = param.and_then(|param| param.deprecated.as_ref());
            let mut parameter = ParameterSpec {
                location: location.clone(),
                name: &binding.wire_name,
                schema: scope
                    .schema_for_type(&binding.ty)?
                    .constrained(param.and_then(|p| p.constraints.as_deref()))?,
                required: binding.requires_presence(kind),
                description: apply_deprecation_note(param.and_then(|p| p.doc.clone()), deprecated),
            }
            .build();
            if deprecated.is_some() {
                parameter.deprecated = Some(Deprecated::True);
            }
            parameters.push(parameter);
        }
    }

    let is_multipart = op.http.request.body.is_multipart();
    let mut multipart_encodings = Vec::new();
    let request_schema = match &op.http.request.body.shape {
        HttpRequestBodyShape::Empty => None,
        HttpRequestBodyShape::SingleValue {
            ty, source_param, ..
        } => {
            let schema = if xidl_parser::rest_hir::is_byte_sequence(ty) {
                SchemaScope::binary_schema()
            } else {
                scope.schema_for_type(ty)?
            };
            Some(describe(source_param, schema)?)
        }
        HttpRequestBodyShape::Object { fields } => {
            let mut object = ObjectBuilder::new().schema_type(Type::Object);
            for field in fields {
                let field_schema = if is_multipart {
                    let part_kind = field.resolved_multipart_kind();
                    multipart_encodings.push((field.field_name.clone(), part_kind));
                    match part_kind {
                        HttpMultipartPartKind::Binary => SchemaScope::binary_schema(),
                        HttpMultipartPartKind::BinaryList => scope.binary_list_schema(&field.ty),
                        HttpMultipartPartKind::Text
                        | HttpMultipartPartKind::TextList
                        | HttpMultipartPartKind::Json => scope.schema_for_type(&field.ty)?,
                    }
                } else {
                    scope.schema_for_type(&field.ty)?
                };
                object = object.property(
                    field.field_name.clone(),
                    describe(&field.source_param, field_schema)?,
                );
                if !field.optional {
                    object = object.required(&field.field_name);
                }
            }
            Some(RefOr::T(Schema::from(object)))
        }
        HttpRequestBodyShape::Stream {
            item_ty,
            source_param,
            ..
        } => Some(describe(source_param, scope.schema_for_type(item_ty)?)?),
    };

    let response_schema = match &op.http.response.body.shape {
        HttpResponseBodyShape::Empty => None,
        HttpResponseBodyShape::ReturnOnly { ty } => Some(scope.schema_for_type(ty)?),
        HttpResponseBodyShape::SingleValue { ty, source } => {
            Some(describe_output(source, scope.schema_for_type(ty)?)?)
        }
        HttpResponseBodyShape::Object { fields } => {
            let mut object = ObjectBuilder::new().schema_type(Type::Object);
            for field in fields {
                object = object.property(
                    field.field_name.clone(),
                    describe_output(&field.source, scope.schema_for_type(&field.ty)?)?,
                );
                object = object.required(&field.field_name);
            }
            Some(RefOr::T(Schema::from(object)))
        }
        HttpResponseBodyShape::Stream {
            item_ty,
            item_source,
            ..
        } => Some(describe_output(
            item_source,
            scope.schema_for_type(item_ty)?,
        )?),
    };

    let mut final_request_schema = request_schema.clone();
    let mut final_response_schema = response_schema.clone();
    if matches!(op.meta.stream.kind, Some(HttpStreamKind::Bidi)) {
        final_request_schema = final_request_schema.map(array_schema);
        final_response_schema = final_response_schema.map(array_schema);
    }

    let (security_requirements, security) = op
        .meta
        .security
        .as_ref()
        .map(|profile| {
            let requirements = profile.requirements.clone();
            let openapi = requirements
                .iter()
                .cloned()
                .map(openapi_security_requirement)
                .collect::<Vec<_>>();
            (Some(requirements), Some(openapi))
        })
        .unwrap_or((None, None));

    let request_content_type = op
        .http
        .request
        .body
        .content_type
        .clone()
        .unwrap_or_else(|| "application/json".to_string());
    let response_content_type = op
        .http
        .response
        .body
        .content_type
        .clone()
        .unwrap_or_else(|| "application/json".to_string());

    let response_status = op.http.response.status.clone();
    let mut response_headers = op
        .http
        .response
        .header
        .iter()
        .map(|binding| {
            Ok((
                binding.wire_name.clone(),
                describe_output(&binding.source, scope.schema_for_type(&binding.ty)?)?,
            ))
        })
        .collect::<IdlcResult<Vec<_>>>()?;
    if !op.http.response.cookie.is_empty() {
        response_headers.push((
            "Set-Cookie".into(),
            ObjectBuilder::new().schema_type(Type::String).into(),
        ));
    }

    Ok(MethodInfo {
        http_method: op.meta.method,
        paths: op
            .meta
            .routes
            .iter()
            .map(|route| openapi_path_template(&route.path))
            .collect(),
        operation_id: operation_id(scope.module_path, interface_name, &op.meta.name),
        parameters,
        request_body: final_request_schema.map(|schema| {
            if is_multipart {
                SchemaScope::multipart_request_body(schema, &multipart_encodings)
            } else {
                request_body_schema(schema, &request_content_type)
            }
        }),
        request_stream_item_schema: matches!(op.meta.stream.kind, Some(HttpStreamKind::Client))
            .then_some(request_schema)
            .flatten(),
        response_status,
        response_headers,
        version_response_header: None,
        response_schema: final_response_schema,
        response_stream_item_schema: matches!(op.meta.stream.kind, Some(HttpStreamKind::Server))
            .then_some(response_schema)
            .flatten(),
        summary: op.meta.doc.as_ref().map(|doc| {
            doc.trim_start()
                .lines()
                .map(str::trim)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        }),
        description: apply_deprecation_note(op.meta.doc.clone(), op.meta.deprecated.as_ref()),
        deprecated: op
            .meta
            .deprecated
            .as_ref()
            .map(|value| value.deprecated)
            .unwrap_or(false),
        security_requirements,
        security,
        response_content_type,
        tag: interface_name.to_string(),
        is_websocket: matches!(op.meta.stream.kind, Some(HttpStreamKind::Bidi)),
        websocket_subprotocol: op
            .meta
            .websocket
            .as_ref()
            .and_then(|cfg| cfg.subprotocol.clone()),
        representations: op
            .http
            .response
            .representations
            .iter()
            .map(|repr| {
                let schema = if repr.is_byte {
                    SchemaScope::binary_schema()
                } else {
                    scope.schema_for_type(&repr.ty)?
                };
                Ok(RepresentationInfo {
                    content_type: repr.content_type.as_str().to_string(),
                    schema,
                })
            })
            .collect::<IdlcResult<Vec<_>>>()?,
        raises: op
            .meta
            .raises
            .iter()
            .filter_map(|refer| {
                exceptions
                    .iter()
                    .find(|e| e.ident == refer.ident && e.module_path == refer.module_path)
            })
            .map(|exception| {
                let exception_scope = scope.in_module(&exception.module_path);
                let mut headers: Vec<_> = exception
                    .headers
                    .iter()
                    .map(|member| {
                        Ok((
                            member.wire_name.clone(),
                            exception_scope
                                .schema_for_type(&member.ty)?
                                .constrained(member.constraints.as_deref())?,
                        ))
                    })
                    .collect::<IdlcResult<_>>()?;
                if !exception.cookies.is_empty() {
                    headers.push((
                        "Set-Cookie".into(),
                        ObjectBuilder::new().schema_type(Type::String).into(),
                    ));
                }
                let schema = (!exception.body.is_empty())
                    .then(|| exception_scope.schema_ref(&exception.ident));
                Ok(ExceptionResponseInfo {
                    status: exception.status.to_string(),
                    description: apply_deprecation_note(
                        exception.doc.clone(),
                        exception
                            .deprecated
                            .as_ref()
                            .filter(|_| exception.doc.is_some()),
                    )
                    .unwrap_or_else(|| format!("Error: {}", exception.ident)),
                    headers,
                    schema,
                })
            })
            .collect::<IdlcResult<_>>()?,
    })
}

fn validate_stream_contract(op: &HttpOperation) -> IdlcResult<()> {
    validate_rest_stream_target(
        op,
        RestStreamSupport {
            target: "openapi",
            supports_bidi: true,
            requires_json_websocket: false,
            supports_raw_upgrade: true,
        },
    )
}
