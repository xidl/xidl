use super::components::ComponentSchemas;
use super::naming::openapi_method_name;
use super::operation::{MethodInfo, render_http_operation};
use super::schema::parameter_schema;
use super::scope::SchemaScope;
use super::security::register_security_schemes;
use super::stream::{OpenApiStreamPatch, request_stream_content_type, stream_patch_item_schema};
use crate::error::{IdlcError, IdlcResult};
use crate::openapi::RefOr;
use crate::openapi::path::{ParameterIn, PathItem, Paths};
use crate::openapi::schema::{ObjectBuilder, Schema, Type};
use crate::openapi::server::Server;
use std::collections::BTreeMap;
use xidl_parser::hir;
use xidl_parser::rest_hir::{HttpOperationPublication, RestHirDocument};

#[derive(Default)]
pub(crate) struct OpenApiContext {
    pub(super) components: ComponentSchemas,
    pub(crate) security_schemes: BTreeMap<String, crate::openapi::security::SecurityScheme>,
    pub(crate) paths: Paths,
    pub(crate) webhooks: BTreeMap<String, RefOr<PathItem>>,
    pub(crate) info_title: Option<String>,
    pub(crate) info_version: Option<String>,
    pub(crate) servers: Vec<Server>,
    pub(crate) tags: BTreeMap<String, Option<String>>,
    pub(crate) stream_patches: Vec<OpenApiStreamPatch>,
}

impl OpenApiContext {
    pub(crate) fn new(rest_hir: &RestHirDocument) -> Self {
        Self {
            info_title: rest_hir.document.package.clone(),
            info_version: rest_hir.document.version.clone(),
            servers: rest_hir
                .document
                .servers
                .iter()
                .map(|server| {
                    let mut item = Server::new(&server.base_url);
                    item.description = server.description.clone();
                    item
                })
                .collect(),
            ..Self::default()
        }
    }

    pub(crate) fn collect(
        mut self,
        spec: &hir::Specification,
        scope: SchemaScope<'_>,
        rest_hir: &RestHirDocument,
    ) -> IdlcResult<Self> {
        scope.visit(&spec.0, &mut |def, scope| match def {
            hir::Definition::InterfaceDcl(interface) => {
                self.collect_interface(interface, scope, rest_hir)
            }
            _ => self.components.collect(def, scope),
        })?;
        Ok(self)
    }

    fn collect_interface(
        &mut self,
        interface: &hir::InterfaceDcl,
        scope: SchemaScope<'_>,
        rest_hir: &RestHirDocument,
    ) -> IdlcResult<()> {
        let def = match &interface.decl {
            hir::InterfaceDclInner::InterfaceDef(def) => def,
            _ => return Ok(()),
        };
        let Some(http_interface) = rest_hir.find_interface(scope.module_path, &def.header.ident)
        else {
            return Ok(());
        };
        let description = self.tags.entry(def.header.ident.clone()).or_default();
        if description.is_none() {
            description.clone_from(&http_interface.doc);
        }
        for op in &http_interface.operations {
            let mut method =
                render_http_operation(op, scope, &def.header.ident, &rest_hir.document.exceptions)?;
            self.apply_version_parameter(&mut method, rest_hir);
            self.collect_method(method, op.meta.publication)?;
        }
        Ok(())
    }

    /// Declares the optional request parameter and fixed header response value.
    fn apply_version_parameter(&self, method: &mut MethodInfo, rest_hir: &RestHirDocument) {
        let Some(parameter) = &rest_hir.document.version_parameter else {
            return;
        };
        let location = match parameter.location {
            xidl_parser::hir::HttpParameterLocation::Header => ParameterIn::Header,
            xidl_parser::hir::HttpParameterLocation::Query => ParameterIn::Query,
            xidl_parser::hir::HttpParameterLocation::Cookie => ParameterIn::Cookie,
        };
        let description = match &rest_hir.document.version {
            Some(version) => format!("API version; this document describes {version}."),
            None => "API version.".to_string(),
        };
        let mut schema = ObjectBuilder::new().schema_type(Type::String);
        if let Some(version) = &rest_hir.document.version {
            schema = schema.enum_values(Some([version.as_str()]));
        }
        let schema_ref = RefOr::T(Schema::from(schema));
        let insert_at = method
            .parameters
            .iter()
            .take_while(|parameter| {
                matches!(
                    parameter.parameter_in,
                    ParameterIn::Path | ParameterIn::Query
                )
            })
            .count();
        method.parameters.insert(
            insert_at,
            parameter_schema(
                location,
                &parameter.name,
                schema_ref.clone(),
                false,
                Some(description.clone()),
            ),
        );
        if parameter.location == xidl_parser::hir::HttpParameterLocation::Header {
            method.version_response_header = Some((parameter.name.clone(), schema_ref));
        }
    }

    fn collect_method(
        &mut self,
        method: MethodInfo,
        publication: HttpOperationPublication,
    ) -> IdlcResult<()> {
        if let Some(security_requirements) = &method.security_requirements {
            register_security_schemes(&mut self.security_schemes, security_requirements);
        }

        if publication == HttpOperationPublication::Webhook {
            let key = &method.operation_id;
            if method
                .parameters
                .iter()
                .any(|parameter| parameter.parameter_in == ParameterIn::Path)
            {
                return Err(IdlcError::fmt(format!(
                    "xidl openapi: webhook '{key}' has path parameters without a Paths Object template; webhook keys are operation identifiers"
                )));
            }
            if self.webhooks.contains_key(key) {
                return Err(IdlcError::fmt(format!(
                    "xidl openapi: duplicate webhook operationId '{key}'"
                )));
            }
            self.collect_stream_patches(&method, key, publication)?;
            let item = self.build_path_item(&method);
            self.webhooks.insert(key.clone(), RefOr::T(item));
            return Ok(());
        }
        for path in &method.paths {
            // PathItem::merge_operations keeps the first binding across interfaces.
            // A discarded operation must not register schemas or stream patches.
            if self
                .paths
                .get_path_operation(path, method.http_method.clone())
                .is_some()
            {
                continue;
            }
            self.collect_stream_patches(&method, path, publication)?;
            let item = self.build_path_item(&method);
            self.paths
                .paths
                .entry(path.clone())
                .or_default()
                .merge_operations(item);
        }
        Ok(())
    }

    fn collect_stream_patches(
        &mut self,
        method: &MethodInfo,
        path: &str,
        publication: HttpOperationPublication,
    ) -> IdlcResult<()> {
        if let Some(item_schema) = &method.request_stream_item_schema {
            self.stream_patches.push(OpenApiStreamPatch {
                publication,
                path: path.to_string(),
                method: openapi_method_name(&method.http_method),
                response_status: None,
                content_type: request_stream_content_type(&method.request_body)?,
                item_schema: stream_patch_item_schema(item_schema, "request")?,
            });
        }
        if let Some(item_schema) = &method.response_stream_item_schema {
            self.stream_patches.push(OpenApiStreamPatch {
                publication,
                path: path.to_string(),
                method: openapi_method_name(&method.http_method),
                response_status: Some(method.response_status.clone()),
                content_type: method.response_content_type.clone(),
                item_schema: stream_patch_item_schema(item_schema, "response")?,
            });
        }
        Ok(())
    }
}
