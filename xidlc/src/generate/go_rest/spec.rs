use crate::error::IdlcResult;
use xidl_parser::hir;
use xidl_parser::rest_hir::RestHirDocument;

use super::{
    GoRestRenderBlocks, GoRestRenderContext, GoRestRenderMode, GoRestRenderOutput, GoRestRenderer,
};

pub(crate) fn render_spec(
    spec: &hir::Specification,
    package_name: &str,
    rest_hir: &RestHirDocument,
    properties: &xidl_parser::hir::ParserProperties,
) -> IdlcResult<String> {
    let renderer = GoRestRenderer::new()?;
    let context = GoRestRenderContext {
        renderer: &renderer,
        rest_hir,
        mode: GoRestRenderMode::from_properties(properties)?,
        packages: crate::generate::go::GoPackages::of(properties),
        names: crate::generate::go::GoNames::collect(spec),
        versioned_modules: properties
            .get(xidl_parser::versioning::API_VERSION_MODULES_PROPERTY)
            .and_then(serde_json::Value::as_array)
            .is_some_and(|modules| !modules.is_empty()),
    };
    let mut template_properties = crate::targets::TemplateProperties::sanitize(properties);
    template_properties.insert(
        crate::targets::ENABLE_CLIENT_PROPERTY.to_string(),
        context.mode.enable_client.into(),
    );
    template_properties.insert(
        crate::targets::ENABLE_SERVER_PROPERTY.to_string(),
        context.mode.enable_server.into(),
    );
    let mut blocks = GoRestRenderBlocks::default();
    for def in &spec.0 {
        blocks.extend(render_definition(def, &[], &context)?);
    }
    renderer.render_spec(&GoRestRenderOutput {
        package_name: package_name.to_string(),
        blocks,
        opt: template_properties,
        imports: context.packages.imports(),
    })
}

fn render_definition(
    def: &hir::Definition,
    prefix: &[String],
    context: &GoRestRenderContext<'_>,
) -> IdlcResult<GoRestRenderBlocks> {
    let mut blocks = GoRestRenderBlocks::default();
    match def {
        hir::Definition::ModuleDcl(module) => {
            let mut next = prefix.to_vec();
            next.push(module.ident.clone());
            for def in &module.definition {
                blocks.extend(render_definition(def, &next, context)?);
            }
        }
        hir::Definition::InterfaceDcl(interface) => {
            blocks.extend(super::interface::render_interface(
                interface, prefix, context,
            )?);
        }
        _ => {}
    }
    Ok(blocks)
}
