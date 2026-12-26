use super::model::{ClientClassContext, MethodModel, TsHttpBlocks};
use super::renderer::TypescriptRestRenderer;
use super::server::ServerClass;
use crate::error::IdlcResult;
use crate::generate::typescript::definition::names::ts_ident;
use method::OperationModelInput;
use render_types::{render_request_types, render_response_types};
use xidl_parser::hir;
use xidl_parser::rest_hir::{HttpParameterLocation, RestHirDocument};

mod client;
mod exceptions;
pub(super) mod helpers;
mod method;
mod multipart;
mod render_types;
mod representations;
mod response_schema;
pub(crate) mod text_aliases;
mod websocket_helpers;

/// Inputs for rendering one TypeScript REST interface block set.
pub(crate) struct RenderInterfaceInput<'a> {
    pub(crate) interface: &'a hir::InterfaceDcl,
    pub(crate) module_path: &'a [String],
    pub(crate) renderer: &'a TypescriptRestRenderer,
    pub(crate) rest_hir: &'a RestHirDocument,
    pub(crate) text_aliases: &'a text_aliases::TextAliases,
}

impl RenderInterfaceInput<'_> {
    pub(crate) fn render(self) -> IdlcResult<TsHttpBlocks> {
        let Self {
            interface,
            module_path,
            renderer,
            rest_hir,
            text_aliases,
        } = self;
        let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
            return Ok(TsHttpBlocks::default());
        };
        let Some(http_interface) = rest_hir.find_interface(module_path, &def.header.ident) else {
            return Ok(TsHttpBlocks::default());
        };
        let methods = http_interface
            .operations
            .iter()
            .map(|op| {
                MethodModel::for_operation(OperationModelInput {
                    interface_name: def.header.ident.as_str(),
                    module_path,
                    op,
                    exceptions: &rest_hir.document.exceptions,
                    text_aliases,
                })
            })
            .collect::<IdlcResult<Vec<_>>>()?;
        let mut out = TsHttpBlocks::default();
        for method in &methods {
            render_request_types(&mut out, method, module_path, renderer)?;
            render_response_types(&mut out, method, module_path, renderer)?;
        }
        let api_version = rest_hir
            .document
            .api_version(module_path)
            .map(str::to_string);
        let version_parameter = rest_hir.document.version_parameter.clone();
        out.client.push(client::render(
            renderer,
            &ClientClassContext {
                doc: crate::generate::utils::doc::js_doc_lines(http_interface.doc.as_deref()),
                client_name: ts_ident(&def.header.ident), // Template adds 'Client'
                methods: methods
                    .iter()
                    .cloned()
                    .map(MethodModel::into_client_context)
                    .collect(),
                version_parameter: version_parameter.clone(),
                api_version: api_version.clone(),
                cookie_version: version_parameter
                    .as_ref()
                    .is_some_and(|parameter| parameter.location == HttpParameterLocation::Cookie),
            },
        )?);
        let (ws_client_helpers, ws_server_helpers) = websocket_helpers::WebsocketHelpers::render(
            &methods,
            renderer,
            version_parameter.as_ref().zip(api_version.as_deref()),
        )?;
        out.client.extend(ws_client_helpers);
        out.server.extend(ws_server_helpers);
        let fixed_response_headers = version_parameter
            .as_ref()
            .zip(api_version.as_ref())
            .filter(|(parameter, _)| parameter.location == HttpParameterLocation::Header)
            .map(|(parameter, value)| (parameter.name.clone(), value.clone()))
            .into_iter()
            .collect();
        out.server.push(
            ServerClass::new(http_interface, module_path, methods, fixed_response_headers)?
                .render(renderer)?,
        );

        Ok(out)
    }
}
