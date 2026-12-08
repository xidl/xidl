use super::super::{
    CollectionBoundsPass, DiagnoseOptions, HirProjectionKind, HttpUnionPass, JsonRpcProtocolPass,
    Pipeline, RestProtocolPass, StructInheritancePass, UnionCasePass, VersioningPass,
};
use crate::diagnostic::{DiagnosticBag, DiagnosticCode, HirDiagnosticPass};
use crate::parser::FsIncludeResolver;

#[test]
fn diagnose_source_allows_disjoint_versioned_http_routes_and_combines_ast_and_hir_passes() {
    let valid_versioned = r#"
        @version enum Versions { v1, v2 };
        interface Pets {
            @removed(Versions::v2) @get(path = "/pets") string list_v1();
            @added(Versions::v2) @get(path = "/pets") string list_v2();
        };
    "#;
    let mut resolver = FsIncludeResolver;
    let valid_bag = Pipeline::diagnose_source(
        valid_versioned,
        DiagnoseOptions::new("pets.idl"),
        &mut resolver,
    );
    assert!(valid_bag.is_empty(), "{:?}", valid_bag.as_slice());

    let combined = r#"
        struct Base { string id; };
        struct Child : Base {
            @optinal string extra;
            string id;
        };
    "#;
    let bag = Pipeline::diagnose_source(
        combined,
        DiagnoseOptions::new("combined.idl"),
        &mut resolver,
    );
    assert!(
        bag.as_slice()
            .iter()
            .any(|item| item.code == DiagnosticCode::MisspelledAnnotation)
    );
    assert!(
        bag.as_slice()
            .iter()
            .any(|item| item.code == DiagnosticCode::SemanticError)
    );
}

#[test]
fn diagnose_source_rejects_http_route_segment_parameter_affixes() {
    let source = r#"
        module ecs {
            struct StartReq {
                string regionId;
            };

            struct StartResp {
                string id;
            };

            interface Ecs {
                @get(path = "/v1/ecs/instances/{id}")
                StartResp get(@path string id);

                @post(path = "/v1/ecs/instances/{id}:start")
                StartResp start(@path string id, in StartReq body);

                @post(path = "/v1/ecs/instances/{id}:stop")
                StartResp stop(@path string id, in StartReq body);
            };
        };
    "#;
    let mut resolver = FsIncludeResolver;
    let bag = Pipeline::diagnose_source(
        source,
        DiagnoseOptions::new("ecs.idl").with_protocol(HirProjectionKind::Http),
        &mut resolver,
    );
    let diagnostics = bag.as_slice();
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    assert!(diagnostics.iter().all(|item| {
        item.code == DiagnosticCode::ProtocolError
            && item.message.contains("must occupy a full path segment")
    }));
    assert_eq!(diagnostics[0].location.as_deref(), Some("ecs::Ecs::start"));
    assert_eq!(diagnostics[1].location.as_deref(), Some("ecs::Ecs::stop"));
}

#[test]
fn individual_hir_diagnostic_passes_implement_trait() {
    let mut resolver = FsIncludeResolver;
    let ast = crate::parser::parser_text("struct Item { string id; };").unwrap();
    let spec =
        Pipeline::lower_source_spec(ast, std::path::Path::new("item.idl"), &mut resolver).unwrap();
    let mut bag = DiagnosticBag::new();
    let passes: Vec<Box<dyn HirDiagnosticPass>> = vec![
        Box::new(UnionCasePass),
        Box::new(HttpUnionPass),
        Box::new(StructInheritancePass),
        Box::new(CollectionBoundsPass::default()),
        Box::new(VersioningPass),
        Box::new(RestProtocolPass::default()),
        Box::new(JsonRpcProtocolPass),
    ];
    for pass in passes {
        pass.run(&spec, &mut bag);
    }
    assert!(bag.is_empty());
}
