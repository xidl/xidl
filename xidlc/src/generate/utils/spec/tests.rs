use xidl_parser::{hir, parser::parser_text};

fn parse_spec(source: &str) -> hir::Specification {
    xidl_parser::pipeline::Pipeline::lower_spec_default(
        parser_text(source).expect("parse IDL fixture"),
    )
    .expect("lower IDL fixture")
}

#[cfg(any(feature = "gen-typescript-rest", feature = "gen-rust-jsonrpc"))]
#[test]
fn strip_interfaces_drops_interfaces_and_empty_modules() {
    let spec = parse_spec(
        r#"
        struct Root { string id; };
        interface Forward;
        module only_iface {
            interface Service {
                struct Local { long value; };
                void ping();
            };
        };
        module outer {
            module empty_inner {
                interface Service {
                    void ping();
                };
            };
        };
        module mixed {
            struct Shared { string name; };
            interface Service {
                void ping();
            };
        };
        "#,
    );

    let stripped = super::strip_interfaces(spec);
    assert_eq!(stripped.0.len(), 2);
    assert!(matches!(
        &stripped.0[0],
        hir::Definition::TypeDcl(hir::TypeDcl::ConstrTypeDcl(
            hir::ConstrTypeDcl::StructDcl(item)
        )) if item.ident == "Root"
    ));
    let hir::Definition::ModuleDcl(module) = &stripped.0[1] else {
        panic!("expected retained mixed module");
    };
    assert_eq!(module.ident, "mixed");
    assert_eq!(module.definition.len(), 1);
    assert!(matches!(
        &module.definition[0],
        hir::Definition::TypeDcl(hir::TypeDcl::ConstrTypeDcl(
            hir::ConstrTypeDcl::StructDcl(item)
        )) if item.ident == "Shared"
    ));
    assert!(
        super::strip_interfaces(hir::Specification(Vec::new()))
            .0
            .is_empty()
    );
}

#[cfg(any(feature = "gen-go-rest", feature = "gen-go-jsonrpc"))]
#[test]
fn strip_interface_operations_retains_interface_models() {
    let spec = parse_spec(
        r#"
        struct Root { string id; };
        interface Forward;
        interface Empty {};
        module only_ops {
            interface Service {
                void ping();
            };
        };
        module mixed {
            interface Service {
                struct Item { string id; };
                const long VERSION = 1;
                exception Failed { string message; };
                attribute string title;
                void ping();
            };
        };
        "#,
    );

    let stripped = super::strip_interface_operations(spec);
    assert_eq!(stripped.0.len(), 2);
    assert!(matches!(
        &stripped.0[0],
        hir::Definition::TypeDcl(hir::TypeDcl::ConstrTypeDcl(
            hir::ConstrTypeDcl::StructDcl(item)
        )) if item.ident == "Root"
    ));
    let hir::Definition::ModuleDcl(module) = &stripped.0[1] else {
        panic!("expected retained mixed module");
    };
    assert_eq!(module.ident, "mixed");
    assert_eq!(module.definition.len(), 1);
    let hir::Definition::InterfaceDcl(interface) = &module.definition[0] else {
        panic!("expected retained interface model container");
    };
    let hir::InterfaceDclInner::InterfaceDef(def) = &interface.decl else {
        panic!("expected interface definition");
    };
    assert_eq!(def.header.ident, "Service");
    let exports = &def.interface_body.as_ref().expect("interface body").0;
    assert_eq!(exports.len(), 3);
    assert!(matches!(
        &exports[0],
        hir::Export::TypeDcl(hir::TypeDcl::ConstrTypeDcl(
            hir::ConstrTypeDcl::StructDcl(item)
        )) if item.ident == "Item"
    ));
    assert!(matches!(&exports[1], hir::Export::ConstDcl(c) if c.ident == "VERSION"));
    assert!(matches!(&exports[2], hir::Export::ExceptDcl(e) if e.ident == "Failed"));
    assert!(
        super::strip_interface_operations(hir::Specification(Vec::new()))
            .0
            .is_empty()
    );
}
