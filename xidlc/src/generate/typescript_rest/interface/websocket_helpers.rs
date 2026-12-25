use super::super::model::MethodModel;
use super::super::renderer::TypescriptRestRenderer;
use super::super::types::RestTsType;
use crate::error::IdlcResult;
use crate::generate::typescript::definition::contexts::{FieldTypeContext, TsType};
use crate::generate::typescript::definition::names::ts_prop_name;
use serde::Serialize;
use xidl_parser::hir::VersionParameter;

#[derive(Serialize)]
pub(super) struct WebsocketHelpers<'a> {
    name: String,
    path: &'a str,
    subprotocol: Option<&'a str>,
    stream_in: TsType,
    stream_out: RestTsType,
    version_parameter: Option<&'a VersionParameter>,
    api_version: Option<&'a str>,
}

impl WebsocketHelpers<'_> {
    fn input_type(method: &MethodModel) -> TsType {
        let handshake = method
            .path_params
            .iter()
            .map(|param| param.key_name.as_str())
            .chain(
                method
                    .query_params
                    .iter()
                    .map(|param| param.key_name.as_str()),
            )
            .chain(
                method
                    .header_params
                    .iter()
                    .map(|param| param.key_name.as_str()),
            )
            .chain(
                method
                    .cookie_params
                    .iter()
                    .map(|param| param.key_name.as_str()),
            )
            .map(ts_prop_name)
            .collect::<std::collections::HashSet<_>>();
        let fields = method
            .request_fields
            .iter()
            .filter(|field| !handshake.contains(&field.prop))
            .map(|field| FieldTypeContext {
                prop: field.prop.clone(),
                ty: field.ty.clone(),
                optional: field.optional,
                doc: Vec::new(),
            })
            .collect::<Vec<_>>();
        if fields.is_empty() {
            TsType::Primitive("never".into())
        } else {
            TsType::InlineStruct(fields)
        }
    }

    pub(super) fn render(
        methods: &[MethodModel],
        renderer: &TypescriptRestRenderer,
        version: Option<(&VersionParameter, &str)>,
    ) -> IdlcResult<(Vec<String>, Vec<String>)> {
        let mut client = Vec::new();
        let mut server = Vec::new();
        for method in methods.iter().filter(|method| method.is_websocket) {
            let context = WebsocketHelpers {
                name: method.name.to_ascii_lowercase(),
                path: &method.path,
                subprotocol: method.websocket_subprotocol.as_deref(),
                stream_in: Self::input_type(method),
                stream_out: if method.response_fields.is_empty() {
                    RestTsType::base(TsType::Primitive("never".into()))
                } else {
                    method.return_ty.clone()
                },
                version_parameter: version.map(|(parameter, _)| parameter),
                api_version: version.map(|(_, value)| value),
            };
            client.push(renderer.render_template("websocket_client.ts.j2", &context)?);
            server.push(renderer.render_template("websocket_server.ts.j2", &context)?);
        }
        Ok((client, server))
    }
}
