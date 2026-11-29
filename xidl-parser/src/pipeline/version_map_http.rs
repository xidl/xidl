//! Supplies REST operation facts to the language-neutral version map.

use crate::error::ParserResult;
use crate::hir::{ParamDcl, Specification, VisitScopedNames};
use crate::rest_hir::{
    self, HttpOperation, HttpOperationSource, HttpParam, HttpParamKind,
    project_params::sources::ParameterSources,
};
use crate::versioning::map::{
    OperationSource, OperationSurface, ParameterBinding, ParameterBindingResolver, render_type,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

struct RestParameterResolver(ParameterSources);

impl ParameterBindingResolver for RestParameterResolver {
    fn request(&self, param: &ParamDcl) -> Result<Option<ParameterBinding>, String> {
        self.0.request(param).map(|opt| opt.map(parameter_binding))
    }

    fn response(&self, param: &ParamDcl) -> Result<Option<ParameterBinding>, String> {
        self.0.response(param).map(|opt| opt.map(parameter_binding))
    }
}

pub(super) fn collect_operations(
    spec: &Specification,
) -> ParserResult<BTreeMap<String, OperationSurface>> {
    let rest = rest_hir::project(spec)?;
    let mut operations = BTreeMap::new();
    for interface in rest.interfaces {
        let interface_path = interface
            .module_path
            .iter()
            .skip(1)
            .cloned()
            .chain(std::iter::once(interface.name.clone()))
            .collect::<Vec<_>>()
            .join("::");
        for mut operation in interface.operations {
            if let Some(version) = interface.module_path.first() {
                operation.remove_root_namespace(version);
            }
            let source = operation_source(operation.meta.source);
            let parameter_resolver: Option<Arc<dyn ParameterBindingResolver>> =
                (source == OperationSource::Method).then(|| {
                    Arc::new(RestParameterResolver(ParameterSources::new(
                        operation.meta.method,
                        operation.meta.stream.kind,
                        &operation.meta.routes,
                    ))) as Arc<dyn ParameterBindingResolver>
                });
            let descriptor = operation_descriptor(&operation);
            let params = operation_params(&operation);
            operations.insert(
                format!("{interface_path}.{}", operation.meta.name),
                OperationSurface {
                    source,
                    parameter_resolver,
                    descriptor,
                    params,
                },
            );
        }
    }
    Ok(operations)
}

fn operation_source(source: HttpOperationSource) -> OperationSource {
    match source {
        HttpOperationSource::Method => OperationSource::Method,
        HttpOperationSource::AttributeGet => OperationSource::AttributeGet,
        HttpOperationSource::AttributeSet => OperationSource::AttributeSet,
        HttpOperationSource::AttributeWatch => OperationSource::AttributeWatch,
    }
}

fn parameter_binding(param: HttpParam) -> ParameterBinding {
    ParameterBinding {
        name: param.name,
        location: param_kind(param.kind).to_string(),
        wire_name: param.wire_name,
        optional: param.optional,
    }
}

fn operation_descriptor(operation: &HttpOperation) -> BTreeMap<String, Value> {
    descriptor([
        (
            "method",
            Value::String(method_name(operation.meta.method).to_string()),
        ),
        (
            "route",
            operation
                .meta
                .routes
                .first()
                .map(|route| Value::String(route.path.clone()))
                .unwrap_or(Value::Null),
        ),
        (
            "routes",
            Value::Array(
                operation
                    .meta
                    .routes
                    .iter()
                    .map(route_descriptor)
                    .map(Value::Object)
                    .collect(),
            ),
        ),
        (
            "return_type",
            operation
                .signature
                .return_type
                .as_ref()
                .map(render_type)
                .map(Value::String)
                .unwrap_or(Value::Null),
        ),
        (
            "raises",
            Value::Array(
                operation
                    .meta
                    .raises
                    .iter()
                    .map(|value| {
                        Value::String(
                            value
                                .module_path
                                .iter()
                                .skip(1)
                                .cloned()
                                .chain(std::iter::once(value.ident.clone()))
                                .collect::<Vec<_>>()
                                .join("::"),
                        )
                    })
                    .collect(),
            ),
        ),
        (
            "request",
            serde_json::to_value(&operation.http.request).unwrap_or(Value::Null),
        ),
        (
            "response",
            serde_json::to_value(&operation.http.response).unwrap_or(Value::Null),
        ),
        (
            "stream",
            serde_json::to_value(operation.meta.stream).unwrap_or(Value::Null),
        ),
        (
            "upgrade_protocol",
            operation
                .meta
                .upgrade_protocol
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        ),
        (
            "upgrade_mode",
            serde_json::to_value(operation.meta.upgrade_mode).unwrap_or(Value::Null),
        ),
        (
            "websocket",
            serde_json::to_value(&operation.meta.websocket).unwrap_or(Value::Null),
        ),
    ])
}

fn operation_params(operation: &HttpOperation) -> BTreeMap<String, BTreeMap<String, Value>> {
    operation
        .http
        .request
        .path
        .iter()
        .map(|param| {
            (
                param_key(HttpParamKind::Path, &param.wire_name),
                param_descriptor(param, HttpParamKind::Path),
            )
        })
        .chain(operation.http.request.query.iter().map(|param| {
            (
                param_key(HttpParamKind::Query, &param.wire_name),
                param_descriptor(param, HttpParamKind::Query),
            )
        }))
        .chain(operation.http.request.header.iter().map(|param| {
            (
                param_key(HttpParamKind::Header, &param.wire_name),
                param_descriptor(param, HttpParamKind::Header),
            )
        }))
        .chain(operation.http.request.cookie.iter().map(|param| {
            (
                param_key(HttpParamKind::Cookie, &param.wire_name),
                param_descriptor(param, HttpParamKind::Cookie),
            )
        }))
        .chain(body_params(operation))
        .collect()
}

fn body_params(operation: &HttpOperation) -> Vec<(String, BTreeMap<String, Value>)> {
    match &operation.http.request.body.shape {
        rest_hir::HttpRequestBodyShape::Empty => Vec::new(),
        rest_hir::HttpRequestBodyShape::SingleValue {
            source_param,
            wire_name,
            ty,
            ..
        } => vec![(
            param_key(HttpParamKind::Body, wire_name),
            descriptor([
                ("name", Value::String(source_param.clone())),
                ("location", Value::String("body".to_string())),
                ("wire_name", Value::String(wire_name.clone())),
                ("type", Value::String(render_type(ty))),
            ]),
        )],
        rest_hir::HttpRequestBodyShape::Object { fields } => fields
            .iter()
            .map(|field| {
                (
                    param_key(HttpParamKind::Body, &field.field_name),
                    descriptor([
                        ("name", Value::String(field.source_param.clone())),
                        ("location", Value::String("body".to_string())),
                        ("wire_name", Value::String(field.field_name.clone())),
                        ("type", Value::String(render_type(&field.ty))),
                        ("optional", Value::Bool(field.optional)),
                    ]),
                )
            })
            .collect(),
        rest_hir::HttpRequestBodyShape::Stream {
            source_param,
            wire_name,
            item_ty,
            ..
        } => vec![(
            param_key(HttpParamKind::Body, wire_name),
            descriptor([
                ("name", Value::String(source_param.clone())),
                ("location", Value::String("body".to_string())),
                ("wire_name", Value::String(wire_name.clone())),
                (
                    "type",
                    Value::String(format!("stream<{}>", render_type(item_ty))),
                ),
                ("optional", Value::Bool(false)),
            ]),
        )],
    }
}

fn route_descriptor(route: &rest_hir::HttpRoute) -> serde_json::Map<String, Value> {
    descriptor([
        ("path", Value::String(route.path.clone())),
        (
            "path_params",
            Value::Array(
                route
                    .path_params
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        ),
        (
            "query_params",
            Value::Array(
                route
                    .query_params
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        ),
    ])
    .into_iter()
    .collect()
}

fn param_key(kind: HttpParamKind, wire_name: &str) -> String {
    format!("{}:{wire_name}", param_kind(kind))
}

fn param_descriptor(
    param: &rest_hir::HttpInputBinding,
    kind: HttpParamKind,
) -> BTreeMap<String, Value> {
    descriptor([
        ("name", Value::String(param.source_param.clone())),
        ("location", Value::String(param_kind(kind).to_string())),
        ("wire_name", Value::String(param.wire_name.clone())),
        ("type", Value::String(render_type(&param.ty))),
        ("optional", Value::Bool(param.optional)),
    ])
}

fn param_kind(kind: HttpParamKind) -> &'static str {
    match kind {
        HttpParamKind::Path => "path",
        HttpParamKind::Query => "query",
        HttpParamKind::Header => "header",
        HttpParamKind::Cookie => "cookie",
        HttpParamKind::Body => "body",
    }
}

fn method_name(method: rest_hir::HttpMethod) -> &'static str {
    match method {
        rest_hir::HttpMethod::Get => "get",
        rest_hir::HttpMethod::Post => "post",
        rest_hir::HttpMethod::Put => "put",
        rest_hir::HttpMethod::Patch => "patch",
        rest_hir::HttpMethod::Delete => "delete",
        rest_hir::HttpMethod::Head => "head",
        rest_hir::HttpMethod::Options => "options",
    }
}

fn descriptor<const N: usize>(entries: [(&str, Value); N]) -> BTreeMap<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}
