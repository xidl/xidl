use super::operation::MethodInfo;
use super::schema::error_schema_ref;
use crate::openapi::header::Header;
use crate::openapi::response::ResponseBuilder;
use crate::openapi::schema::{ObjectBuilder, Schema, Type};
use crate::openapi::{Content, RefOr, ResponsesBuilder};

pub(crate) fn build_operation(method: &MethodInfo) -> crate::openapi::path::Operation {
    let mut responses = ResponsesBuilder::new();
    let reason = method
        .response_status
        .parse::<http::StatusCode>()
        .ok()
        .and_then(|status| status.canonical_reason())
        .unwrap_or("Success");
    let mut ok_response = ResponseBuilder::new().description(reason);
    if !method.representations.is_empty() {
        // `@http` union: one content entry per negotiated representation.
        for representation in &method.representations {
            ok_response = ok_response.content(
                &representation.content_type,
                Content::new(Some::<RefOr<Schema>>(representation.schema.clone())),
            );
        }
    } else if let Some(schema) = &method.response_schema {
        ok_response = ok_response.content(
            &method.response_content_type,
            Content::new(Some::<RefOr<Schema>>(schema.clone())),
        );
    }
    for (name, schema) in &method.response_headers {
        ok_response = ok_response.header(name.clone(), Header::new(schema.clone()));
    }
    responses = responses.response(method.response_status.clone(), ok_response.build());
    // Declared `raises(...)` responses win over the generic defaults below.
    let mut declared_statuses = std::collections::HashSet::new();
    for exception in &method.raises {
        let mut response =
            ResponseBuilder::new().description(format!("Error: {}", exception.ident));
        for (name, schema) in &exception.headers {
            response = response.header(name.clone(), Header::new(schema.clone()));
        }
        if let Some(schema) = &exception.schema {
            response = response.content(
                "application/json",
                Content::new(Some::<RefOr<Schema>>(schema.clone())),
            );
        }
        declared_statuses.insert(exception.status.clone());
        responses = responses.response(exception.status.clone(), response.build());
    }
    if !method.parameters.is_empty() || method.request_body.is_some() {
        responses = add_error_response(responses, "400", "Bad Request", &declared_statuses);
    }
    if method
        .security
        .as_ref()
        .is_some_and(|reqs| !reqs.is_empty())
    {
        responses = add_error_response(responses, "401", "Unauthorized", &declared_statuses);
    }
    responses = add_error_response(
        responses,
        "500",
        "Internal Server Error",
        &declared_statuses,
    );

    let mut responses = responses.build();
    if let Some((name, schema)) = &method.version_response_header {
        for response in responses.responses.values_mut() {
            if let RefOr::T(response) = response {
                response
                    .headers
                    .insert(name.clone(), Header::new(schema.clone()));
            }
        }
    }

    let mut operation = crate::openapi::path::OperationBuilder::new()
        .operation_id(Some(method.operation_id.clone()))
        .deprecated(
            method
                .deprecated
                .then_some(crate::openapi::Deprecated::True),
        )
        .tag(method.tag.clone())
        .responses(responses);
    if method.summary.is_some() || method.description.is_some() {
        operation = operation
            .summary(method.summary.as_deref())
            .description(method.description.as_deref());
    }
    if let Some(security) = &method.security {
        operation = operation.securities(Some(security.clone()));
    }
    for parameter in &method.parameters {
        operation = operation.parameter(parameter.clone());
    }
    if let Some(request_body) = &method.request_body {
        operation = operation.request_body(Some(request_body.clone()));
    }
    if method.is_websocket {
        use crate::openapi::extensions::Extensions;
        use serde_json::json;
        let mut ext = Extensions::default();
        ext.insert("x-protocol".to_string(), json!("websocket"));
        if let Some(sub) = &method.websocket_subprotocol {
            ext.insert("x-websocket-subprotocol".to_string(), json!(sub.clone()));
        }
        operation = operation.extensions(Some(ext));
    }
    operation.build()
}

fn add_error_response(
    responses: ResponsesBuilder,
    status: &str,
    description: &str,
    declared: &std::collections::HashSet<String>,
) -> ResponsesBuilder {
    if declared.contains(status) {
        return responses;
    }
    responses.response(
        status,
        ResponseBuilder::new()
            .description(description)
            .content("application/json", Content::new(Some(error_schema_ref())))
            .build(),
    )
}

pub(crate) fn build_error_schema() -> RefOr<Schema> {
    RefOr::T(Schema::from(
        ObjectBuilder::new()
            .schema_type(Type::Object)
            .property("code", ObjectBuilder::new().schema_type(Type::Integer))
            .required("code")
            .property("msg", ObjectBuilder::new().schema_type(Type::String))
            .required("msg")
            .property("details", ObjectBuilder::new().schema_type(Type::Object)),
    ))
}
