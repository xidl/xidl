use super::{
    TransportDirection, TransportFieldContext, TransportItemContext, TransportTracker,
    TransportTypeDef, TypeRegistry,
};
use xidl_parser::hir::{
    Annotation, Declarator, IntegerType, Member, ScopedName, SimpleDeclarator, StructDcl, TypeSpec,
};

fn widget_struct() -> StructDcl {
    StructDcl {
        annotations: vec![],
        ident: "Widget".to_string(),
        parent: vec![],
        inherited: vec![],
        member: vec![
            Member {
                constraints: None,
                annotations: vec![Annotation::Optional { value: None }],
                ty: TypeSpec::IntegerType(IntegerType::I32),
                ident: vec![Declarator::SimpleDeclarator(SimpleDeclarator(
                    "count".to_string(),
                ))],
                default: None,
                field_id: None,
                recursive: false,
            },
            Member {
                constraints: None,
                annotations: vec![],
                ty: TypeSpec::Boolean,
                ident: vec![Declarator::SimpleDeclarator(SimpleDeclarator(
                    "enabled".to_string(),
                ))],
                default: None,
                field_id: None,
                recursive: false,
            },
        ],
    }
}

fn tracked_item_fields(item: &TransportItemContext) -> &[TransportFieldContext] {
    assert_eq!(item.kind, "struct");
    &item.fields
}

#[test]
fn render_modules_returns_structured_transport_context() {
    let renderer = super::super::RustAxumRenderer::new().expect("renderer");
    let mut tracker = TransportTracker::new("DemoApi");
    let registry = TypeRegistry::from([(
        "demo::Widget".to_string(),
        TransportTypeDef::Struct(widget_struct()),
    )]);

    tracker
        .map_type(
            &TypeSpec::ScopedName(ScopedName {
                name: vec!["demo".to_string(), "Widget".to_string()],
                is_root: false,
            }),
            TransportDirection::In,
            super::super::scope::TypeScope::new(&registry, &["demo".to_string()], &renderer.models),
        )
        .expect("track widget type");

    let modules = tracker
        .render_modules(&registry, &["demo".to_string()], &renderer)
        .expect("render transport modules");
    let item = modules
        .inbound
        .items
        .first()
        .expect("expected one transport item");
    let fields = tracked_item_fields(item);

    assert_eq!(modules.inbound.name, "__xidl_in_DemoApi");
    assert_eq!(item.transport_ident, "demo_Widget");
    assert_eq!(item.public_path, "super::Widget");
    assert!(!item.has_skipped_members);
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name, "count");
    assert_eq!(fields[0].ty, "Option<i32>");
    assert!(fields[0].optional);
    assert_eq!(fields[0].encode_expr, "value.count");
    assert_eq!(fields[0].decode_expr, "value.count");
    assert_eq!(fields[1].name, "enabled");
    assert_eq!(fields[1].ty, "bool");
}

#[test]
fn skipped_members_mark_the_public_struct_for_default_fallback() {
    let renderer = super::super::RustAxumRenderer::new().expect("renderer");
    let mut widget = widget_struct();
    widget.member[1].annotations = vec![Annotation::Skip];

    let mut tracker = TransportTracker::new("DemoApi");
    let registry =
        TypeRegistry::from([("demo::Widget".to_string(), TransportTypeDef::Struct(widget))]);

    tracker
        .map_type(
            &TypeSpec::ScopedName(ScopedName {
                name: vec!["demo".to_string(), "Widget".to_string()],
                is_root: false,
            }),
            TransportDirection::Out,
            super::super::scope::TypeScope::new(&registry, &["demo".to_string()], &renderer.models),
        )
        .expect("track widget type");

    let modules = tracker
        .render_modules(&registry, &["demo".to_string()], &renderer)
        .expect("render transport modules");
    let item = modules
        .outbound
        .items
        .first()
        .expect("expected one transport item");

    assert_eq!(tracked_item_fields(item).len(), 1);
    assert!(item.has_skipped_members);
}

#[test]
fn inherited_base_is_a_flattened_transport_field() {
    let renderer = super::super::RustAxumRenderer::new().expect("renderer");
    let base = widget_struct();
    let mut child = widget_struct();
    child.ident = "Child".to_string();
    child.member = vec![Member {
        constraints: None,
        annotations: vec![],
        ty: TypeSpec::Boolean,
        ident: vec![Declarator::SimpleDeclarator(SimpleDeclarator(
            "active".to_string(),
        ))],
        default: None,
        field_id: None,
        recursive: false,
    }];
    child.parent = vec![ScopedName {
        name: vec!["demo".to_string(), "Widget".to_string()],
        is_root: false,
    }];

    let registry = TypeRegistry::from([
        ("demo::Widget".to_string(), TransportTypeDef::Struct(base)),
        ("demo::Child".to_string(), TransportTypeDef::Struct(child)),
    ]);
    let mut tracker = TransportTracker::new("DemoApi");
    tracker
        .map_type(
            &TypeSpec::ScopedName(ScopedName {
                name: vec!["demo".to_string(), "Child".to_string()],
                is_root: false,
            }),
            TransportDirection::Out,
            super::super::scope::TypeScope::new(&registry, &["demo".to_string()], &renderer.models),
        )
        .expect("track child type");
    let modules = tracker
        .render_modules(&registry, &["demo".to_string()], &renderer)
        .expect("render transport modules");
    let child = modules
        .outbound
        .items
        .iter()
        .find(|item| item.transport_ident == "demo_Child")
        .expect("child transport item");
    assert_eq!(child.fields[0].name, "base");
    assert!(child.fields[0].flatten);
    assert_eq!(child.fields[0].ty, "__xidl_out_DemoApi::demo_Widget");
    assert_eq!(child.fields[0].encode_expr, "value.base.into()");
    assert_eq!(child.fields[0].decode_expr, "value.base.into()");
}

#[test]
fn exception_header_and_cookie_fields_skip_body_serialization_from_rest_hir() {
    let typed = xidl_parser::parser::parser_text(
        r#"
        @http(429)
        exception RateLimited {
            @header("Retry-After") string retry_after;
            @cookie("session") string session_id;
            string detail;
        };
        "#,
    )
    .expect("parse exception idl");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower hir");
    let rest_hir = xidl_parser::rest_hir::project(&spec).expect("project rest hir");
    let registry = super::build_type_registry(&spec.0);
    let mut renderer = super::super::RustAxumRenderer::new().expect("renderer");
    renderer.extend(&std::collections::HashMap::new(), rest_hir);

    let mut tracker = TransportTracker::new("LimitApi");
    tracker
        .map_type(
            &TypeSpec::ScopedName(ScopedName {
                name: vec!["RateLimited".to_string()],
                is_root: false,
            }),
            TransportDirection::Out,
            super::super::scope::TypeScope::new(&registry, &[], &renderer.models),
        )
        .expect("track exception type");

    let modules = tracker
        .render_modules(&registry, &[], &renderer)
        .expect("render transport modules");
    let item = modules
        .outbound
        .items
        .first()
        .expect("projected exception transport item");
    let fields = tracked_item_fields(item);
    assert!(
        fields
            .iter()
            .find(|f| f.name == "retry_after")
            .expect("header")
            .serde_skip
    );
    assert!(
        fields
            .iter()
            .find(|f| f.name == "session_id")
            .expect("cookie")
            .serde_skip
    );
    assert!(
        !fields
            .iter()
            .find(|f| f.name == "detail")
            .expect("body")
            .serde_skip
    );
}
