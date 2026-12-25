use crate::error::IdlcResult;
use crate::generate::rust::util::{rust_ident, rust_passthrough_attrs_from_annotations};
use crate::generate::rust_axum::RustAxumRenderOutput;
use crate::generate::rust_axum::interface::RenderEnv;
use crate::generate::rust_axum::interface::interface_attr::render_attr_operation_from_http;
use crate::generate::rust_axum::interface::interface_http::security_context;
use crate::generate::rust_axum::interface::interface_method::render_op_from_http;
use crate::generate::rust_axum::transport::TransportTracker;
use serde_json::json;
use xidl_parser::hir;
use xidl_parser::rest_hir::HttpOperationSource;
use xidl_parser::rest_hir::semantics::HttpSecurityOrigin;

pub(crate) fn render_interface_def(
    def: &hir::InterfaceDef,
    interface_annotations: &[hir::Annotation],
    env: RenderEnv<'_>,
) -> IdlcResult<RustAxumRenderOutput> {
    let mut out = RustAxumRenderOutput::default();
    let mut methods = Vec::new();
    let mut transport = TransportTracker::new(&def.header.ident);
    let rest_hir = env.renderer.rest_hir()?;
    let Some(http_interface) = rest_hir.find_interface(env.module_path, &def.header.ident) else {
        return Ok(out);
    };

    for operation in &http_interface.operations {
        let method = match operation.meta.source {
            HttpOperationSource::Method => {
                render_op_from_http(operation, &def.header.ident, env, &mut transport)?
            }
            HttpOperationSource::AttributeGet
            | HttpOperationSource::AttributeSet
            | HttpOperationSource::AttributeWatch => {
                render_attr_operation_from_http(operation, &def.header.ident, env, &mut transport)?
            }
        };
        methods.push(method);
    }

    let transport_modules = transport.render_modules(env.registry, env.module_path)?;
    let interface_security_profile = http_interface
        .operations
        .iter()
        .filter_map(|operation| operation.meta.security.as_ref())
        .find(|profile| profile.origin == HttpSecurityOrigin::Interface)
        .cloned();
    let interface_security = security_context(&interface_security_profile);
    let has_interface_security = interface_security.has_basic_auth
        || interface_security.has_bearer_auth
        || !interface_security.api_key_requirements.is_empty();
    let interface_auth_ty = interface_security.auth_ty;

    let version_parameter = rest_hir
        .document
        .version_parameter
        .as_ref()
        .zip(rest_hir.document.api_version(env.module_path))
        .map(|(parameter, value)| {
            json!({
                "location": parameter.location,
                "name": format!("{:?}", parameter.name),
                "header_name": format!("{:?}", parameter.name.to_ascii_lowercase()),
                "value": format!("{value:?}"),
                "cookie": format!("{:?}", format!("{}={}", parameter.name,
                    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC))),
            })
        });
    let ctx = json!({
        "metadata": rest_hir.document,
        "version_parameter": version_parameter,
        "ident": rust_ident(&def.header.ident),
        "doc": crate::generate::utils::doc::doc_lines(http_interface.doc.as_deref()),
        "methods": methods,
        "rust_attrs": rust_passthrough_attrs_from_annotations(interface_annotations),
        "inbound_transport": transport_modules.inbound,
        "outbound_transport": transport_modules.outbound,
        "has_interface_security": has_interface_security,
        "interface_auth_ty": interface_auth_ty,
    });
    out.source
        .push(env.renderer.render_template("interface.rs.j2", &ctx)?);
    Ok(out)
}
