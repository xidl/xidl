mod exceptions;
mod interface_binding;
mod interface_client;
mod interface_meta;
mod interface_meta_support;
mod interface_server;
mod interface_server_support;
mod interface_templates;
mod interface_types;
mod stream;
pub(crate) use exceptions::ExceptionContext;

use crate::error::IdlcResult;
use crate::generate::go_rest::{GoRestRenderBlocks, MethodMeta};
use serde::Serialize;
use xidl_parser::hir;
use xidl_parser::rest_hir::HttpOperationSource;

use super::{GoRestRenderContext, GoRestRenderer};
use interface_client::render_client;
pub(crate) use interface_meta::build_method_meta;
use interface_server::render_server;
use interface_types::render_method_types;

#[derive(Serialize)]
struct ServiceInterfaceTemplate<'a> {
    interface_name: &'a str,
    doc: String,
    methods: Vec<ServiceMethodTemplate<'a>>,
}

#[derive(Serialize)]
struct ServiceMethodTemplate<'a> {
    doc: &'a str,
    signature: String,
}

pub(crate) fn render_interface(
    interface: &hir::InterfaceDcl,
    prefix: &[String],
    context: &GoRestRenderContext<'_>,
) -> IdlcResult<GoRestRenderBlocks> {
    let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
        return Ok(GoRestRenderBlocks::default());
    };
    let interface_name = super::definition::export_name(prefix, &def.header.ident);
    let Some(http_interface) = context.rest_hir.find_interface(prefix, &def.header.ident) else {
        return Ok(GoRestRenderBlocks::default());
    };
    let methods = http_interface
        .operations
        .iter()
        .filter(|operation| {
            matches!(
                operation.meta.source,
                HttpOperationSource::Method
                    | HttpOperationSource::AttributeGet
                    | HttpOperationSource::AttributeSet
            )
        })
        .map(|operation| {
            let mut method =
                build_method_meta(&interface_name, operation, http_interface, context)?;
            method.exceptions = ExceptionContext::collect(operation, context)?;
            Ok(method)
        })
        .collect::<IdlcResult<Vec<_>>>()?;

    let mut blocks = GoRestRenderBlocks {
        has_exceptions: methods.iter().any(|method| !method.exceptions.is_empty()),
        has_exception_body: methods
            .iter()
            .flat_map(|method| &method.exceptions)
            .any(|exception| exception.has_body),
        ..Default::default()
    };

    let service = ServiceInterfaceTemplate {
        doc: context.renderer.render_doc(http_interface.doc.as_deref())?,
        interface_name: &interface_name,
        methods: methods
            .iter()
            .map(|method| ServiceMethodTemplate {
                doc: &method.doc,
                signature: service_method_signature(method),
            })
            .collect(),
    };
    let mut server = context
        .renderer
        .render_template("service_interface.go.j2", &service)?;
    server.push_str("\n\n");
    render_server(&mut server, &interface_name, &methods, context.renderer)?;
    blocks.push_server(server);

    let mut client = String::new();
    render_client(&mut client, &service, &methods, context.renderer)?;
    blocks.push_client(client);

    let mut shared = String::new();
    for method in &methods {
        render_method_types(&mut shared, method, context.renderer)?;
        if !method.is_websocket {
            exceptions::ExceptionCodec::new(method).render(&mut shared, context.renderer)?;
        }
    }
    blocks.push_shared(shared);
    Ok(blocks)
}

fn service_method_signature(method: &MethodMeta) -> String {
    use xidl_parser::rest_hir::semantics::HttpStreamKind;

    match method.stream_kind {
        Some(HttpStreamKind::Server) => {
            let item = method.return_ty.as_deref().unwrap_or("string");
            format!(
                "{}(ctx context.Context, req *{}, stream xidlgohttp.ServerStreamWriter[{item}]) error",
                method.method_name, method.request_struct
            )
        }
        Some(HttpStreamKind::Client) => format!(
            "{}(ctx context.Context, stream *xidlgohttp.ClientStreamReader[{}]) (*{}, error)",
            method.method_name, method.request_struct, method.response_struct
        ),
        Some(HttpStreamKind::Bidi) => {
            let mut args = format!(
                "ctx context.Context, stream *xidlgohttp.WSBidiStream[{}, {}]",
                method.stream_in_ty, method.stream_out_ty
            );
            for param in &method.handshake_params {
                let ty = if param.optional {
                    format!("*{}", param.ty)
                } else {
                    param.ty.clone()
                };
                args.push_str(&format!(", {} {ty}", param.field_name.to_ascii_lowercase()));
            }
            format!("{}({args}) error", method.method_name)
        }
        None => format!(
            "{}(ctx context.Context, req *{}) (*{}, error)",
            method.method_name, method.request_struct, method.response_struct
        ),
    }
}
