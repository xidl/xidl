use crate::error::{ParseError, ParserResult};
use crate::hir;

use super::attr::project_attribute_group;
use super::collect::{ExportRef, visit_definitions, visit_exports};
use super::mapping;
use super::model::{HttpException, HttpExceptionRef, HttpRepresentation, HttpUnion};
use super::project_params::{project_params, sources::ParameterSources};
use super::route::{
    auto_default_method_path, operation_id, parse_route_template, route_from_annotations,
};
use super::semantics::{
    HttpStreamKind, UpgradeMode, classify_upgrade_protocol, effective_cors, effective_deprecated,
    effective_media_type, effective_security_with_origin, has_annotation, http_stream_config,
    parse_upgrade_protocol, parse_websocket_config, validate_http_annotations,
};
use super::validate::{
    MultipartValidationInput, RouteBindingIndex, UpgradeValidationInput, VersionParameterValidator,
    WebhookValidator, effective_basic_auth_realm, validate_head_constraints,
    validate_request_shape, validate_route_bindings, validate_stream_method, validate_stream_shape,
    validate_unique_route_bindings, validate_websocket_stream_items,
};
use super::{
    HttpDocumentMetadata, HttpDocumentServer, HttpInterface, HttpOperation, HttpOperationMeta,
    HttpOperationSource, ProjectOptions, RestHirDocument,
};

/// Projects a lowered IDL specification into a REST/HTTP HIR document with default options.
pub fn project(spec: &hir::Specification) -> ParserResult<RestHirDocument> {
    project_with_options(spec, &ProjectOptions::default())
}

/// Projects a specification with stage-level typed metadata.
pub fn project_with_options(
    spec: &hir::Specification,
    options: &ProjectOptions,
) -> ParserResult<RestHirDocument> {
    let mut ctx = ProjectionContext::default();
    // Exceptions and `@http` unions first: operations resolve against them.
    ctx.collect_exceptions(&spec.0, &mut Vec::new())?;
    ctx.document.http_unions = HttpUnion::collect(&spec.0)?;
    ctx.collect_spec(spec, &mut Vec::new())?;
    super::types::TypeDeclarations::collect(&spec.0)
        .normalize(&mut ctx.interfaces, &mut ctx.exceptions)
        .map_err(parse_err)?;
    for interface in &ctx.interfaces {
        for operation in &interface.operations {
            operation.validate_stream_exceptions(&ctx.exceptions)?;
        }
    }
    WebhookValidator::validate(&ctx.interfaces).map_err(parse_err)?;
    ctx.document.exceptions = ctx.exceptions;
    ctx.document.version_parameter = options.version_parameter.clone();
    ctx.document.version_values = options.version_values.iter().cloned().collect();
    if let Some(parameter) = &ctx.document.version_parameter {
        let validator = VersionParameterValidator::new(parameter);
        validator.validate().map_err(parse_err)?;
        validator
            .validate_interfaces(&ctx.interfaces, &ctx.document.exceptions)
            .map_err(parse_err)?;
    }
    Ok(RestHirDocument {
        spec: spec.clone(),
        document: ctx.document,
        interfaces: ctx.interfaces,
    })
}

fn parse_err(message: String) -> ParseError {
    ParseError::Message(message)
}

#[derive(Default)]
struct ProjectionContext {
    document: HttpDocumentMetadata,
    exceptions: Vec<HttpException>,
    interfaces: Vec<HttpInterface>,
}

impl ProjectionContext {
    fn collect_exceptions(
        &mut self,
        definitions: &[hir::Definition],
        module_path: &mut Vec<String>,
    ) -> ParserResult<()> {
        visit_definitions(
            definitions,
            module_path,
            &mut |definition, path| match definition {
                hir::Definition::ExceptDcl(except) => {
                    self.exceptions.push(HttpException::from_hir(except, path)?);
                    Ok::<(), ParseError>(())
                }
                _ => Ok::<(), ParseError>(()),
            },
        )
    }

    fn collect_spec(
        &mut self,
        spec: &hir::Specification,
        module_path: &mut Vec<String>,
    ) -> ParserResult<()> {
        visit_definitions(&spec.0, module_path, &mut |definition, path| {
            self.collect_def(definition, path)
        })
    }

    fn collect_def(&mut self, def: &hir::Definition, module_path: &[String]) -> ParserResult<()> {
        match def {
            hir::Definition::Pragma(pragma) => self.apply_pragma(pragma),
            hir::Definition::InterfaceDcl(interface) => {
                if let Some(interface) = project_interface(
                    interface,
                    module_path,
                    &self.exceptions,
                    &self.document.http_unions,
                )? {
                    self.interfaces.push(interface);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn apply_pragma(&mut self, pragma: &hir::Pragma) {
        match pragma {
            hir::Pragma::XidlcPackage(value) if !value.is_empty() => {
                self.document.package = Some(hir::trim_pragma_value(value));
            }
            hir::Pragma::XidlcVersion(value) if !value.is_empty() => {
                self.document.version = Some(hir::trim_pragma_value(value));
            }
            hir::Pragma::XidlcService {
                base_url,
                description,
            } if !base_url.is_empty() => {
                self.document.servers.push(HttpDocumentServer {
                    base_url: base_url.clone(),
                    description: description.clone(),
                });
            }
            _ => {}
        }
    }
}

fn project_interface(
    interface: &hir::InterfaceDcl,
    module_path: &[String],
    exceptions: &[HttpException],
    http_unions: &[HttpUnion],
) -> ParserResult<Option<HttpInterface>> {
    let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
        return Ok(None);
    };
    validate_http_annotations(
        &format!("interface '{}'", def.header.ident),
        &interface.annotations,
    )
    .map_err(ParseError::Message)?;

    let mut operations = Vec::new();
    let projection = OperationProjection {
        interface_name: &def.header.ident,
        module_path,
        interface_annotations: &interface.annotations,
        exceptions,
        http_unions,
    };
    visit_exports(def, &mut |export| {
        match export {
            ExportRef::Operation(op) => operations.push(projection.project(op)?),
            ExportRef::Attribute(attr) => operations.extend(project_attribute_group(
                &def.header.ident,
                module_path,
                &interface.annotations,
                attr,
            )?),
        }
        Ok::<(), ParseError>(())
    })?;

    validate_unique_route_bindings(&def.header.ident, &operations).map_err(parse_err)?;

    Ok(Some(HttpInterface {
        doc: hir::Annotation::documentation(&interface.annotations),
        name: def.header.ident.clone(),
        module_path: module_path.to_vec(),
        operations,
    }))
}

/// Inputs shared by every operation projected from one interface.
pub(super) struct OperationProjection<'a> {
    pub(super) interface_name: &'a str,
    pub(super) module_path: &'a [String],
    pub(super) interface_annotations: &'a [hir::Annotation],
    pub(super) exceptions: &'a [HttpException],
    pub(super) http_unions: &'a [HttpUnion],
}

impl OperationProjection<'_> {
    pub(super) fn project(&self, op: &hir::OpDcl) -> ParserResult<HttpOperation> {
        validate_http_annotations(&format!("operation '{}'", op.ident), &op.annotations)
            .map_err(ParseError::Message)?;
        let mut stream = http_stream_config(&op.annotations).map_err(ParseError::Message)?;
        validate_stream_shape(&op.ident, stream).map_err(parse_err)?;
        let has_upgrade = has_annotation(&op.annotations, "upgrade");
        let has_stream_annotation = has_annotation(&op.annotations, "server_stream")
            || has_annotation(&op.annotations, "client_stream")
            || has_annotation(&op.annotations, "bidi_stream");
        if has_upgrade && has_stream_annotation {
            return Err(parse_err(
                "@upgrade cannot be combined with @server_stream/@client_stream/@bidi_stream"
                    .to_string(),
            ));
        }

        let upgrade_protocol = parse_upgrade_protocol(&op.annotations).map_err(parse_err)?;
        let upgrade_mode = upgrade_protocol
            .as_deref()
            .map(classify_upgrade_protocol)
            .transpose()
            .map_err(parse_err)?;
        let websocket = match upgrade_mode {
            Some(mode) => parse_websocket_config(&op.annotations, mode).map_err(parse_err)?,
            None => None,
        };
        // WebSocket mode is projected as a bidirectional stream plus WS config.
        if upgrade_mode == Some(UpgradeMode::WebSocket) {
            stream.kind = Some(HttpStreamKind::Bidi);
        }

        let default_method = if matches!(
            stream.kind,
            Some(HttpStreamKind::Server) | Some(HttpStreamKind::Bidi)
        ) || has_upgrade
        {
            super::HttpMethod::Get
        } else {
            super::HttpMethod::Post
        };
        let (method, mut route_paths) =
            route_from_annotations(&op.annotations, default_method).map_err(parse_err)?;
        validate_stream_method(&op.ident, stream.kind, method).map_err(parse_err)?;
        if route_paths.is_empty() {
            route_paths.push(auto_default_method_path(op, method).map_err(parse_err)?);
        }
        let routes = route_paths
            .iter()
            .map(|path| parse_route_template(path).map_err(parse_err))
            .collect::<ParserResult<Vec<_>>>()?;
        let sources = ParameterSources::new(method, stream.kind, &routes);
        let projected_params = project_params(op, &sources).map_err(parse_err)?;
        let request_params = projected_params.request_params;
        let response_params = projected_params.response_params;

        validate_route_bindings(
            &op.ident,
            &routes,
            &RouteBindingIndex {
                request_params: &request_params,
                path: &projected_params.path_binding_count,
                query: &projected_params.query_binding_count,
            },
        )
        .map_err(parse_err)?;
        let allow_handshake_params = upgrade_mode == Some(UpgradeMode::WebSocket);
        validate_request_shape(
            &op.ident,
            stream.kind,
            &request_params,
            allow_handshake_params,
        )
        .map_err(parse_err)?;
        validate_head_constraints(
            &op.ident,
            method,
            &response_params,
            match &op.ty {
                hir::OpTypeSpec::Void => None,
                hir::OpTypeSpec::TypeSpec(ty) => Some(ty),
            },
        )
        .map_err(parse_err)?;

        UpgradeValidationInput {
            op_name: &op.ident,
            upgrade_mode,
            method,
            request_params: &request_params,
            return_type: match &op.ty {
                hir::OpTypeSpec::Void => None,
                hir::OpTypeSpec::TypeSpec(ty) => Some(ty),
            },
        }
        .validate()
        .map_err(parse_err)?;
        if upgrade_mode == Some(UpgradeMode::WebSocket) {
            validate_websocket_stream_items(&op.ident, &request_params, &response_params)
                .map_err(parse_err)?;
        }

        let request_content_type =
            effective_media_type(self.interface_annotations, &op.annotations, "request");
        let response_content_type =
            effective_media_type(self.interface_annotations, &op.annotations, "response");
        MultipartValidationInput {
            op_name: &op.ident,
            request_content_type: request_content_type.as_deref(),
            stream_kind: stream.kind,
            request_params: &request_params,
        }
        .validate()
        .map_err(parse_err)?;
        let cors = effective_cors(self.interface_annotations, &op.annotations)
            .map_err(ParseError::Message)?;
        let security = effective_security_with_origin(self.interface_annotations, &op.annotations)
            .map_err(ParseError::Message)?;
        let basic_auth_realm =
            effective_basic_auth_realm(self.interface_annotations, &op.annotations);
        let deprecated = effective_deprecated(&[&op.annotations, self.interface_annotations])
            .map_err(ParseError::Message)?;

        let return_type = match &op.ty {
            hir::OpTypeSpec::Void => None,
            hir::OpTypeSpec::TypeSpec(ty) => Some(ty.clone()),
        };

        let signature = mapping::build_operation_signature(op).map_err(parse_err)?;
        let http = mapping::HttpMappingInput {
            method,
            stream: &stream,
            request_content_type: request_content_type.as_deref(),
            response_content_type: response_content_type.as_deref(),
            request_params: &request_params,
            response_params: &response_params,
            return_type: &return_type,
        }
        .for_operation(op, has_upgrade)
        .map_err(parse_err)?;
        let raises = HttpExceptionRef::for_operation(op, self.module_path, self.exceptions)?;
        let mut operation = HttpOperation {
            meta: HttpOperationMeta {
                doc: hir::Annotation::documentation(&op.annotations),
                annotations: op.annotations.clone(),
                name: op.ident.clone(),
                operation_id: operation_id(self.module_path, self.interface_name, &op.ident),
                publication: super::HttpOperationPublication::from_annotations(
                    self.interface_annotations,
                    &op.annotations,
                ),
                source: HttpOperationSource::Method,
                method,
                routes,
                stream,
                cors,
                security,
                basic_auth_realm,
                deprecated,
                upgrade_protocol,
                upgrade_mode,
                websocket,
                raises,
            },
            signature,
            http,
        };
        operation.http.response.representations = HttpRepresentation::for_operation(
            &operation,
            self.module_path,
            self.http_unions,
            has_upgrade,
        )?;
        Ok(operation)
    }
}
