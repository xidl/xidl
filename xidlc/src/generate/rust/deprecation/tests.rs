use super::DeprecatedReferences;
use xidl_parser::hir;
use xidl_parser::pipeline::Pipeline;

fn parse_spec(source: &str) -> hir::Specification {
    let typed = xidl_parser::parser::parser_text(source).expect("parse typed ast");
    Pipeline::lower_spec_default(typed).expect("lower HIR")
}

fn scoped(parts: &[&str], is_root: bool) -> hir::ScopedName {
    hir::ScopedName {
        name: parts.iter().map(|part| (*part).to_string()).collect(),
        is_root,
    }
}

fn scoped_type(parts: &[&str], is_root: bool) -> hir::TypeSpec {
    hir::TypeSpec::ScopedName(scoped(parts, is_root))
}

fn scope(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

fn deprecated_annotation() -> hir::Annotation {
    hir::Annotation::Builtin {
        name: "deprecated".to_string(),
        params: None,
    }
}

fn member_of(name: &str, ty: hir::TypeSpec) -> hir::Member {
    hir::Member {
        annotations: Vec::new(),
        constraints: None,
        ty,
        ident: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
            name.to_string(),
        ))],
        default: None,
        field_id: None,
        recursive: false,
    }
}

#[test]
fn resolves_deprecated_declarations_across_kinds_and_scopes() {
    let spec = parse_spec(
        r#"
        @deprecated struct RootOld { string id; };
        struct RootFresh { string id; };
        @deprecated typedef string OldAlias;
        @deprecated exception OldError { string reason; };
        @deprecated enum OldEnum { first, second };
        @deprecated union OldUnion switch (long) { case 1: long value; };
        @deprecated bitset OldBits { bitfield<1> flag; };
        @deprecated bitmask OldMask { READ };

        module legacy {
            @deprecated struct Item { string id; };
            module inner {
                @deprecated struct Deep { string id; };
            };
        };
        "#,
    );
    let refs = DeprecatedReferences::collect(&spec);

    for name in [
        "RootOld", "OldAlias", "OldError", "OldEnum", "OldUnion", "OldBits", "OldMask",
    ] {
        assert!(
            refs.type_references_deprecated(&[], &scoped_type(&[name], false)),
            "{name} should resolve as deprecated at root"
        );
        assert!(
            refs.type_references_deprecated(&scope(&["legacy"]), &scoped_type(&[name], true)),
            "::{name} should resolve as deprecated from nested scope"
        );
    }
    assert!(!refs.type_references_deprecated(&[], &scoped_type(&["RootFresh"], false)));
    assert!(refs.type_references_deprecated(&scope(&["legacy"]), &scoped_type(&["Item"], false)));
    assert!(
        refs.type_references_deprecated(
            &scope(&["legacy"]),
            &scoped_type(&["inner", "Deep"], false)
        )
    );
    assert!(
        refs.type_references_deprecated(
            &scope(&["legacy", "inner"]),
            &scoped_type(&["Item"], false)
        )
    );
}

#[test]
fn resolves_super_prefixed_paths_relative_to_module_scope() {
    let spec = parse_spec(
        r#"
        @deprecated struct RootOld { string id; };
        @deprecated module legacy {
            struct Channel { string name; };
        };
        module outer {
            @deprecated struct DeprecatedItem { string id; };
            module child {
                struct Active { string id; };
            };
            module nested {
                module leaf {
                    struct Holder { string id; };
                };
            };
        };
        "#,
    );
    let refs = DeprecatedReferences::collect(&spec);

    assert!(refs.type_references_deprecated(
        &scope(&["outer", "child"]),
        &scoped_type(&["super", "DeprecatedItem"], false)
    ));
    assert!(refs.type_references_deprecated(
        &scope(&["current"]),
        &scoped_type(&["super", "legacy", "Channel"], false)
    ));
    assert!(refs.type_references_deprecated(
        &scope(&["outer", "nested", "leaf"]),
        &scoped_type(&["super", "super", "DeprecatedItem"], false)
    ));
    assert!(refs.type_references_deprecated(
        &scope(&["outer", "child"]),
        &scoped_type(&["super", "super", "RootOld"], false)
    ));
    assert!(!refs.type_references_deprecated(
        &scope(&["outer"]),
        &scoped_type(&["super", "super", "RootOld"], false)
    ));
    assert!(!refs.type_references_deprecated(
        &scope(&["outer", "nested"]),
        &scoped_type(&["super", "child", "Active"], false)
    ));
}

#[test]
fn detects_deprecated_types_inside_collections_and_templates() {
    let spec = parse_spec("@deprecated struct Old { string id; };");
    let refs = DeprecatedReferences::collect(&spec);

    let seq = hir::TypeSpec::SequenceType(hir::SequenceType {
        ty: Box::new(scoped_type(&["Old"], false)),
        len: None,
    });
    let map_val = hir::TypeSpec::MapType(hir::MapType {
        key: Box::new(hir::TypeSpec::StringType(hir::StringType { bound: None })),
        value: Box::new(scoped_type(&["Old"], false)),
        len: None,
    });
    let map_key = hir::TypeSpec::MapType(hir::MapType {
        key: Box::new(scoped_type(&["Old"], false)),
        value: Box::new(hir::TypeSpec::Boolean),
        len: None,
    });
    let template = hir::TypeSpec::TemplateType(hir::TemplateType {
        ident: "Wrapper".to_string(),
        args: vec![hir::TypeSpec::Boolean, scoped_type(&["Old"], false)],
    });

    assert!(refs.type_references_deprecated(&[], &seq));
    assert!(refs.type_references_deprecated(&[], &map_val));
    assert!(refs.type_references_deprecated(&[], &map_key));
    assert!(refs.type_references_deprecated(&[], &template));
    assert!(!refs.type_references_deprecated(&[], &hir::TypeSpec::Boolean));
}

#[test]
fn checks_struct_union_exception_and_typedef_declarations() {
    let spec = hir::Specification(vec![
        hir::Definition::ConstrTypeDcl(hir::ConstrTypeDcl::StructForwardDcl(
            hir::StructForwardDcl {
                annotations: vec![deprecated_annotation()],
                ident: "ForwardOld".to_string(),
            },
        )),
        hir::Definition::ConstrTypeDcl(hir::ConstrTypeDcl::UnionForwardDcl(hir::UnionForwardDcl {
            annotations: vec![deprecated_annotation()],
            ident: "ForwardUnionOld".to_string(),
        })),
        hir::Definition::TypeDcl(hir::TypeDcl::TypedefDcl(hir::TypedefDcl {
            annotations: Vec::new(),
            ty: hir::TypedefType::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(hir::StructDcl {
                annotations: vec![deprecated_annotation()],
                ident: "InlineOld".to_string(),
                parent: Vec::new(),
                inherited: Vec::new(),
                member: Vec::new(),
            })),
            decl: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
                "InlineAlias".to_string(),
            ))],
        })),
    ]);
    let refs = DeprecatedReferences::collect(&spec);

    let derived = hir::StructDcl {
        annotations: Vec::new(),
        ident: "Derived".to_string(),
        parent: vec![scoped(&["InlineOld"], false)],
        inherited: Vec::new(),
        member: Vec::new(),
    };
    let with_member = hir::StructDcl {
        annotations: Vec::new(),
        ident: "WithMember".to_string(),
        parent: Vec::new(),
        inherited: Vec::new(),
        member: vec![member_of("old", scoped_type(&["ForwardOld"], false))],
    };
    let fresh_struct = hir::StructDcl {
        annotations: Vec::new(),
        ident: "Fresh".to_string(),
        parent: Vec::new(),
        inherited: Vec::new(),
        member: vec![member_of("id", hir::TypeSpec::Boolean)],
    };
    assert!(refs.struct_references_deprecated(&[], &derived));
    assert!(refs.struct_references_deprecated(&[], &with_member));
    assert!(!refs.struct_references_deprecated(&[], &fresh_struct));

    let union_with_type = hir::UnionDef {
        annotations: Vec::new(),
        ident: "Choice".to_string(),
        switch_type_spec: hir::SwitchTypeSpec::IntegerType(hir::IntegerType::I32),
        case: vec![hir::Case {
            label: vec![hir::CaseLabel::Default],
            element: hir::ElementSpec {
                annotations: Vec::new(),
                constraints: None,
                ty: hir::ElementSpecTy::TypeSpec(scoped_type(&["ForwardUnionOld"], false)),
                value: hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
                    "value".to_string(),
                )),
                field_id: None,
                recursive: false,
            },
            wire_tags: Vec::new(),
        }],
    };
    let union_with_inline = hir::UnionDef {
        annotations: Vec::new(),
        ident: "InlineChoice".to_string(),
        switch_type_spec: hir::SwitchTypeSpec::IntegerType(hir::IntegerType::I32),
        case: vec![hir::Case {
            label: vec![hir::CaseLabel::Default],
            element: hir::ElementSpec {
                annotations: Vec::new(),
                constraints: None,
                ty: hir::ElementSpecTy::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(
                    hir::StructDcl {
                        annotations: Vec::new(),
                        ident: "Payload".to_string(),
                        parent: Vec::new(),
                        inherited: Vec::new(),
                        member: Vec::new(),
                    },
                )),
                value: hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
                    "value".to_string(),
                )),
                field_id: None,
                recursive: false,
            },
            wire_tags: Vec::new(),
        }],
    };
    assert!(refs.union_references_deprecated(&[], &union_with_type));
    assert!(!refs.union_references_deprecated(&[], &union_with_inline));

    let exception = hir::ExceptDcl {
        annotations: Vec::new(),
        ident: "Boom".to_string(),
        member: vec![member_of("item", scoped_type(&["InlineOld"], false))],
    };
    let fresh_exception = hir::ExceptDcl {
        annotations: Vec::new(),
        ident: "Clean".to_string(),
        member: vec![member_of("code", hir::TypeSpec::Boolean)],
    };
    assert!(refs.exception_references_deprecated(&[], &exception));
    assert!(!refs.exception_references_deprecated(&[], &fresh_exception));

    let alias_type = hir::TypedefDcl {
        annotations: Vec::new(),
        ty: hir::TypedefType::TypeSpec(scoped_type(&["InlineOld"], false)),
        decl: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
            "Alias".to_string(),
        ))],
    };
    let fresh_alias = hir::TypedefDcl {
        annotations: Vec::new(),
        ty: hir::TypedefType::TypeSpec(scoped_type(&["Fresh"], false)),
        decl: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
            "FreshAlias".to_string(),
        ))],
    };
    let alias_inline = hir::TypedefDcl {
        annotations: Vec::new(),
        ty: hir::TypedefType::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(derived)),
        decl: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
            "DerivedAlias".to_string(),
        ))],
    };
    assert!(refs.typedef_references_deprecated(&[], &alias_type));
    assert!(!refs.typedef_references_deprecated(&[], &fresh_alias));
    assert!(!refs.typedef_references_deprecated(&[], &alias_inline));
    assert!(!refs.type_references_deprecated(&scope(&["legacy"]), &scoped_type(&["Item"], true)));
    assert!(!refs.type_references_deprecated(
        &scope(&["legacy", "inner"]),
        &scoped_type(&["super", "Item"], true)
    ));
}

#[test]
fn collect_handles_reopened_deprecated_modules_after_lowering() {
    let spec = parse_spec(
        r#"
        module parts {
            @deprecated(since = "2026-05-01")
            module nested {
                struct Deep { string id; };
            };
        };
        module parts {
            struct Sibling { nested::Deep deep; };
        };
        "#,
    );
    let refs = DeprecatedReferences::collect(&spec);

    assert!(
        refs.type_references_deprecated(
            &scope(&["parts"]),
            &scoped_type(&["nested", "Deep"], false)
        )
    );
    assert!(
        !refs.type_references_deprecated(&scope(&["parts"]), &scoped_type(&["Sibling"], false))
    );
}
