use super::context::OpenApiContext;
use super::naming::method_to_openapi;
use super::operation::MethodInfo;
use super::scope::ReferenceStyle;
use crate::openapi::header::Header;
use crate::openapi::response::ResponseBuilder;
use crate::openapi::schema::{ObjectBuilder, Schema, Type};
use crate::openapi::{Content, PathItem, RefOr, Responses, ResponsesBuilder};

impl OpenApiContext {
    /// Builds a path or webhook and registers only the schemas its responses use.
    pub(super) fn build_path_item(&mut self, method: &MethodInfo) -> PathItem {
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
        for exception in &method.raises {
            let mut response = ResponseBuilder::new().description(exception.description.clone());
            for (name, schema) in &exception.headers {
                response = response.header(name.clone(), Header::new(schema.clone()));
            }
            if let Some(schema) = &exception.schema {
                response = response.content(
                    "application/json",
                    Content::new(Some::<RefOr<Schema>>(schema.clone())),
                );
            }
            responses = responses.response(exception.status.clone(), response.build());
        }
        let mut responses = responses.build();
        if !method.parameters.is_empty() || method.request_body.is_some() {
            self.add_default_error(&mut responses, "400", "Bad Request");
        }
        if method
            .security
            .as_ref()
            .is_some_and(|reqs| !reqs.is_empty())
        {
            self.add_default_error(&mut responses, "401", "Unauthorized");
        }
        self.add_default_error(&mut responses, "500", "Internal Server Error");

        PathItem::new(
            method_to_openapi(method.http_method),
            build_operation(method, responses),
        )
    }

    fn add_default_error(&mut self, responses: &mut Responses, status: &str, description: &str) {
        const NAME: &str = "Error";
        // Declared exceptions win. Only a missing response needs the shared schema.
        let std::collections::btree_map::Entry::Vacant(slot) =
            responses.responses.entry(status.to_owned())
        else {
            return;
        };
        self.components
            .schemas
            .entry(NAME.to_owned())
            .or_insert_with(build_error_schema);
        slot.insert(RefOr::T(
            ResponseBuilder::new()
                .description(description)
                .content(
                    "application/json",
                    Content::new(Some(ReferenceStyle::Components.local(NAME))),
                )
                .build(),
        ));
    }
}

fn build_operation(
    method: &MethodInfo,
    mut responses: Responses,
) -> crate::openapi::path::Operation {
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

fn build_error_schema() -> RefOr<Schema> {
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
