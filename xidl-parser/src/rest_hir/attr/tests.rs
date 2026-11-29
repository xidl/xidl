use super::*;

fn project_attribute(
    attr: &hir::AttrDcl,
    interface_name: &str,
    module_path: &[String],
    emit_watch: bool,
) -> Vec<HttpOperation> {
    AttributeProjection {
        interface_name,
        module_path,
        security: None,
        deprecated: None,
        emit_watch,
    }
    .project(attr)
}
use crate::hir::{
    AttrDcl, AttrDclInner, AttrDeclarator, AttrSpec, ReadonlyAttrDeclarator, ReadonlyAttrSpec,
    SimpleDeclarator, StringType, TypeSpec,
};

fn string_ty() -> TypeSpec {
    TypeSpec::StringType(StringType { bound: None })
}

#[test]
fn projects_readonly_and_watch_attributes() {
    let attr = AttrDcl {
        annotations: Vec::new(),
        decl: AttrDclInner::ReadonlyAttrSpec(ReadonlyAttrSpec {
            ty: string_ty(),
            declarator: ReadonlyAttrDeclarator::SimpleDeclarator(vec![SimpleDeclarator(
                "statusFlag".to_string(),
            )]),
        }),
    };
    let ops = project_attribute(&attr, "DeviceApi", &["iot".to_string()], true);
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].meta.source, HttpOperationSource::AttributeGet);
    assert_eq!(ops[0].meta.routes[0].path, "/attribute/statusFlag");
    assert_eq!(ops[1].meta.source, HttpOperationSource::AttributeWatch);
    assert_eq!(ops[1].meta.stream.kind, Some(HttpStreamKind::Server));
}

#[test]
fn projects_readwrite_and_with_raises_attributes() {
    let attr = AttrDcl {
        annotations: Vec::new(),
        decl: AttrDclInner::AttrSpec(AttrSpec {
            ty: string_ty(),
            declarator: AttrDeclarator::SimpleDeclarator(vec![
                SimpleDeclarator("temperatureCelsius".to_string()),
                SimpleDeclarator("pressure".to_string()),
            ]),
        }),
    };
    let ops = project_attribute(&attr, "SensorApi", &["api".to_string()], false);
    assert_eq!(ops.len(), 4);
    assert_eq!(ops[1].meta.source, HttpOperationSource::AttributeSet);
    assert_eq!(ops[1].signature.params[0].name, "temperature_celsius");
    assert_eq!(
        ops[1].http.request.body.content_type.as_deref(),
        Some("text/plain")
    );

    let with_raises = AttrDcl {
        annotations: Vec::new(),
        decl: AttrDclInner::AttrSpec(AttrSpec {
            ty: string_ty(),
            declarator: AttrDeclarator::WithRaises {
                declarator: SimpleDeclarator("mode".to_string()),
                raises: crate::hir::AttrRaisesExpr::SetExcepExpr(crate::hir::SetExcepExpr {
                    expr: crate::hir::ExceptionList(Vec::new()),
                }),
            },
        }),
    };
    let ops = project_attribute(&with_raises, "SensorApi", &[], true);
    assert_eq!(ops.len(), 3);
    assert_eq!(ops[2].meta.name, "watch_attribute_mode");
    assert_eq!(ops[2].meta.operation_id, "SensorApi.watch_attribute_mode");
}
