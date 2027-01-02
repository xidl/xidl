use std::collections::HashMap;
use std::path::Path;

use super::generate;
use super::ident::RustIdent;
use super::scope::{JsonRpcTypeScope, TypeIndex};
use crate::error::IdlcError;
use crate::generate::rust::RustScopedNameResolver;
use crate::jsonrpc::Artifact;
use xidl_parser::hir;

fn render_idl(source: &str, props: HashMap<String, serde_json::Value>) -> String {
    let typed = xidl_parser::parser::parser_text(source).expect("parse idl");
    let hir = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        Path::new("service.idl"),
    )
    .expect("lower hir");
    let doc = xidl_parser::jsonrpc_hir::project(&hir).expect("project jsonrpc hir");
    let artifacts = generate(doc, Path::new("service.idl"), props).expect("generate rust-jsonrpc");
    assert_eq!(artifacts.len(), 1, "expected single merged rust artifact");
    match &artifacts[0] {
        Artifact::File(file) => {
            assert_eq!(file.path, "service.rs");
            file.content.clone()
        }
        other => panic!("expected Artifact::File, got {other:?}"),
    }
}

#[test]
fn rust_ident_escapes_edition_2024_keywords_and_raw_forbidden_idents() {
    for kw in [
        "type", "match", "async", "await", "ref", "move", "in", "gen", "yield", "try",
    ] {
        assert_eq!(RustIdent::escape(kw), format!("r#{kw}"));
        assert_eq!(RustIdent::stem(&RustIdent::escape(kw)), kw);
    }
    for raw_forbidden in ["self", "Self", "super", "crate"] {
        assert_eq!(
            RustIdent::escape(raw_forbidden),
            format!("{raw_forbidden}_")
        );
    }
    assert_eq!(RustIdent::escape("r#match"), "r#match");
    assert_eq!(RustIdent::escape("r#self"), "self_");
    assert_eq!(RustIdent::escape("normal_name"), "normal_name");

    assert!(!RustIdent::needs_camel_allow(""));
    assert!(RustIdent::needs_camel_allow("match"));
    assert!(RustIdent::needs_camel_allow("snake_service"));
    assert!(RustIdent::needs_camel_allow("Device_Api"));
    assert!(!RustIdent::needs_camel_allow("DeviceApi"));
    assert!(!RustIdent::needs_camel_allow("r#DeviceApi"));
}

#[test]
fn rejects_disabled_roles_and_versioned_modules_while_preserving_valid_role_outputs() {
    let source = "interface Echo { string ping(in string msg); };";
    let typed = xidl_parser::parser::parser_text(source).expect("parse idl");
    let hir = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        Path::new("echo.idl"),
    )
    .expect("lower hir");
    let doc = xidl_parser::jsonrpc_hir::project(&hir).expect("project jsonrpc hir");

    let err = generate(
        doc.clone(),
        Path::new("echo.idl"),
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(false)),
            ("enable_server".to_string(), serde_json::Value::Bool(false)),
        ]),
    )
    .expect_err("disabling both client and server must fail");
    assert!(
        matches!(
            &err,
            IdlcError::Rpc(msg) if msg.contains("rust-jsonrpc requires enable_client or enable_server")
        ),
        "expected IdlcError::Rpc, got {err:?}"
    );

    let version_err = generate(
        doc,
        Path::new("echo.idl"),
        HashMap::from([(
            xidl_parser::versioning::API_VERSION_MODULES_PROPERTY.to_string(),
            serde_json::json!(["v1"]),
        )]),
    )
    .expect_err("versioned projection property must be rejected by rust-jsonrpc");
    assert!(
        matches!(&version_err, IdlcError::Fmt(msg) if msg.contains("rust-jsonrpc")),
        "expected IdlcError::Fmt naming rust-jsonrpc, got {version_err:?}"
    );

    let client_only = render_idl(
        source,
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(true)),
            ("enable_server".to_string(), serde_json::Value::Bool(false)),
        ]),
    );
    syn::parse_file(&client_only).expect("client-only output must parse cleanly");
    assert!(client_only.contains("pub trait Echo"));
    assert!(client_only.contains("pub struct EchoClient<S>"));
    assert!(!client_only.contains("pub struct EchoServer<T>"));

    let server_only = render_idl(
        source,
        HashMap::from([
            ("enable_client".to_string(), serde_json::Value::Bool(false)),
            ("enable_server".to_string(), serde_json::Value::Bool(true)),
        ]),
    );
    syn::parse_file(&server_only).expect("server-only output must parse cleanly");
    assert!(server_only.contains("pub trait Echo"));
    assert!(server_only.contains("pub struct EchoServer<T>"));
    assert!(!server_only.contains("pub struct EchoClient<S>"));
}

#[test]
fn type_scope_resolves_parent_sibling_shadowed_root_enum_consts_and_imported_units() {
    let source = r#"
        struct Config {
            string host;
        };
        module shared {
            enum Mode {
                FAST,
                SAFE
            };
            struct Meta {
                string id;
            };
        };
        module app {
            struct Config {
                long port;
            };
            module inner {
                interface Worker {
                    ::Config root_cfg(in Config local_cfg, in shared::Meta meta);
                };
            };
        };
    "#;
    let typed = xidl_parser::parser::parser_text(source).expect("parse idl");
    let spec = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed,
        HashMap::new(),
        Path::new("scope.idl"),
    )
    .expect("lower hir");
    let props: hir::ParserProperties = serde_json::from_value(serde_json::json!({
        "xidl_imports": [
            { "prefix": "ext_pkg", "versions": [] },
            { "prefix": "unused_pkg", "versions": [] }
        ]
    }))
    .expect("props");
    let index = TypeIndex::from_spec(&spec, &props);
    let inner_path = vec!["app".to_string(), "inner".to_string()];
    let scope = JsonRpcTypeScope::new(&index, &inner_path);

    assert_eq!(
        scope.render(&hir::ScopedName {
            name: vec!["Config".to_string()],
            is_root: true,
        }),
        "super::super::Config"
    );
    assert_eq!(
        scope.render(&hir::ScopedName {
            name: vec!["Config".to_string()],
            is_root: false,
        }),
        "super::Config"
    );
    assert_eq!(
        scope.render(&hir::ScopedName {
            name: vec!["shared".to_string(), "Meta".to_string()],
            is_root: false,
        }),
        "super::super::shared::Meta"
    );
    assert_eq!(
        scope.render(&hir::ScopedName {
            name: vec!["ext_pkg".to_string(), "Record".to_string()],
            is_root: false,
        }),
        "super::super::ext_pkg::Record"
    );
    assert_eq!(
        scope.render(&hir::ScopedName {
            name: vec!["crate".to_string(), "local".to_string(), "type".to_string()],
            is_root: false,
        }),
        "crate::local::r#type"
    );
    assert_eq!(
        RustScopedNameResolver::resolve_const(
            &scope,
            &hir::ScopedName {
                name: vec!["shared".to_string(), "Mode".to_string(), "FAST".to_string(),],
                is_root: false,
            }
        ),
        "super::super::shared::Mode::FAST"
    );

    // Imported unit `use crate::<prefix>;` is emitted only for referenced prefixes.
    let importing_idl = r#"
        module app {
            interface Sync {
                ext_pkg::Record pull();
            };
        };
    "#;
    let rendered = render_idl(importing_idl, props);
    assert!(
        rendered.contains("use crate::ext_pkg;"),
        "referenced imported unit must emit `use crate::ext_pkg;`:\n{rendered}"
    );
    assert!(
        !rendered.contains("use crate::unused_pkg;"),
        "unreferenced imported unit must be omitted:\n{rendered}"
    );
    assert!(
        rendered.contains("super::ext_pkg::Record"),
        "nested module must reach file-root import via `super::ext_pkg::Record`:\n{rendered}"
    );
}
