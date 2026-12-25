use super::super::{
    CollectionBoundsPass, DiagnoseOptions, HirDiagnosticPass, HirProjectionKind, HttpUnionPass,
    JsonRpcProtocolPass, Pipeline, RestProtocolPass, StructInheritancePass, UnionCasePass,
    VersioningPass,
};
use crate::diagnostic::{DiagnosticBag, DiagnosticCode};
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
fn individual_hir_diagnostic_passes_report_violations() {
    struct NoopIncludes;
    impl crate::hir::VersionedIncludeExpander for NoopIncludes {
        fn expand(
            &mut self,
            _raw_path: &str,
            _out: &mut Vec<crate::hir::Definition>,
        ) -> crate::error::ParserResult<()> {
            Ok(())
        }
    }

    let cases: [(&str, Box<dyn HirDiagnosticPass>, DiagnosticCode); 7] = [
        (
            "enum Kind { A }; union U switch(Kind) { case A: long a; };",
            Box::new(UnionCasePass),
            DiagnosticCode::SemanticError,
        ),
        (
            "@http union P switch(long) { case 1: string v; };",
            Box::new(HttpUnionPass),
            DiagnosticCode::ProtocolError,
        ),
        (
            "struct Base { string id; }; struct Child : Base { string id; };",
            Box::new(StructInheritancePass),
            DiagnosticCode::SemanticError,
        ),
        (
            "struct S { sequence<string, MISSING> items; };",
            Box::new(CollectionBoundsPass::default()),
            DiagnosticCode::SemanticError,
        ),
        (
            "@version enum V { v1 }; @added(V::v9) struct S { string id; };",
            Box::new(VersioningPass),
            DiagnosticCode::VersioningError,
        ),
        (
            "interface Api { @get(path=\"/a/{id}\") void read(); };",
            Box::new(RestProtocolPass::default()),
            DiagnosticCode::ProtocolError,
        ),
        (
            "interface Api { @server_stream @client_stream void bad(); };",
            Box::new(JsonRpcProtocolPass),
            DiagnosticCode::ProtocolError,
        ),
    ];

    for (source, pass, expected_code) in cases {
        let ast = crate::parser::parser_text(source).unwrap();
        let spec = crate::hir::Specification::lower_raw(ast, &mut NoopIncludes).unwrap();
        let mut bag = DiagnosticBag::new();
        pass.run(&spec, &mut bag);
        assert!(
            bag.as_slice().iter().any(|item| item.code == expected_code),
            "{source}: {:?}",
            bag.as_slice()
        );
    }
}

#[test]
fn streaming_jsonrpc_contract_is_diagnosed_as_jsonrpc_not_http() {
    let valid_stream = r#"
        interface Telemetry {
            @server_stream string watch(in string topic);
            @client_stream void upload(in string chunk, in long batch_size);
            @bidi_stream void chat(in string input, out string output);
        };
    "#;
    let mut resolver = FsIncludeResolver;
    let valid_bag = Pipeline::diagnose_source(
        valid_stream,
        DiagnoseOptions::new("telemetry.idl"),
        &mut resolver,
    );
    assert!(
        valid_bag.is_empty(),
        "streaming JSON-RPC without HTTP verb annotations must not trigger HTTP rules: {:?}",
        valid_bag.as_slice()
    );

    let jsonrpc_collision = r#"
        interface Device {
            @server_stream readonly attribute string status;
            string get_attribute_status();
        };
    "#;
    let collision_bag = Pipeline::diagnose_source(
        jsonrpc_collision,
        DiagnoseOptions::new("device.idl"),
        &mut resolver,
    );
    assert!(
        collision_bag.as_slice().iter().any(|item| {
            item.code == DiagnosticCode::ProtocolError
                && item
                    .message
                    .contains("conflicts with user-defined operation")
        }),
        "streaming JSON-RPC must run JsonRpcProtocolPass: {:?}",
        collision_bag.as_slice()
    );
}
