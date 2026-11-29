use crate::error::ParserResult;
use crate::hir::Specification;

fn lower(source: &str) -> ParserResult<Specification> {
    crate::pipeline::Pipeline::lower_typed_ast(
        crate::parser::parser_text(source)?,
        Default::default(),
        "union-cases.idl",
    )
}

#[test]
fn qualified_enum_labels_remain_as_written_through_typedefs_and_nested_scopes() {
    let spec = lower(
        r#"
        module delivery {
            enum Channel { sms, mms };
            typedef Channel Transport;
            union Payload switch(Transport) {
                case Channel::sms: string text;
                case ::delivery::Channel::mms: string media;
            };
            interface Api {
                enum Status { active, inactive };
                union Result switch(Status) {
                    case Status::active: string value;
                    default: string other;
                };
            };
        };
        "#,
    )
    .expect("explicit enum owners are valid source");
    let serialized = serde_json::to_value(spec).expect("serialize original HIR");
    let labels = &serialized[0]["ModuleDcl"]["definition"][2]["TypeDcl"]["ConstrTypeDcl"]["UnionDef"]
        ["case"];
    assert_eq!(
        labels[0]["label"][0]["Value"]["ScopedName"],
        serde_json::json!({"name": ["Channel", "sms"], "is_root": false})
    );
    assert_eq!(
        labels[1]["label"][0]["Value"]["ScopedName"],
        serde_json::json!({"name": ["delivery", "Channel", "mms"], "is_root": true})
    );
}

#[test]
fn bare_enum_labels_are_rejected_in_every_union_declaration_scope() {
    for (source, path) in [
        (
            "enum Channel { sms }; union Payload switch(Channel) { case sms: string text; };",
            "Payload",
        ),
        (
            "module delivery { enum Channel { sms }; typedef Channel Transport; union Payload switch(Transport) { case sms: string text; }; };",
            "delivery::Payload",
        ),
        (
            "interface Api { enum Channel { sms }; union Payload switch(Channel) { case sms: string text; }; };",
            "Api::Payload",
        ),
        (
            "enum Channel { sms }; typedef union Payload switch(Channel) { case sms: string text; } Alias;",
            "Payload",
        ),
        (
            "enum Channel { sms }; union Outer switch(long) { case 1: union Payload switch(Channel) { case sms: string text; } nested; };",
            "Outer::Payload",
        ),
        (
            "enum Channel { sms, mms }; union Payload switch(Channel) { case Channel::sms: case mms: string text; };",
            "Payload",
        ),
        (
            "enum Channel { sms }; union Payload switch(Channel) { case ::sms: string text; };",
            "Payload",
        ),
    ] {
        let error = lower(source).expect_err("an enum label must name its owner");
        assert!(error.to_string().contains(path), "{error}");
        assert!(error.to_string().contains("Enum::member"), "{error}");
    }
}

#[test]
fn declared_scalar_and_enum_constants_keep_lexical_and_root_bindings() {
    lower(
        r#"
        const long ROOT = 1;
        module delivery {
            const long LIMIT = 2;
            enum Channel { sms };
            const Channel PINNED = Channel::sms;
            typedef long Code;
            union Numeric switch(Code) {
                case LIMIT: string local;
                case ::ROOT: string root;
                case LIMIT + 1: string expression;
                default: string other;
            };
            union Pinned switch(Channel) { case PINNED: string text; };
            module nested {
                union Numeric switch(long) { case LIMIT: string ancestor; };
            };
            interface Api {
                const long LOCAL = 3;
                union Numeric switch(long) { case LOCAL: string local; };
            };
        };
        "#,
    )
    .expect("constant labels are distinct from unqualified enumerators");
}

#[test]
fn constants_in_other_scopes_do_not_authorize_bare_enum_labels() {
    for source in [
        "module other { const long sms = 1; }; enum Channel { sms }; union Payload switch(Channel) { case sms: string text; };",
        "module delivery { const long sms = 1; enum Channel { sms }; union Payload switch(Channel) { case ::sms: string text; }; };",
    ] {
        let error = lower(source).expect_err("the constant must resolve in this lexical scope");
        assert!(error.to_string().contains("case label 'sms'"), "{error}");
    }
}

#[test]
fn literals_and_default_labels_keep_their_existing_contract() {
    lower(
        r#"
        union Numeric switch(long) {
            case -1: string negative;
            case 1: case 2: string positive;
            default: string other;
        };
        union Boolean switch(boolean) { case TRUE: string yes; case FALSE: string no; };
        union Character switch(char) { case 'x': string value; default: string other; };
        "#,
    )
    .expect("literal and default labels require no enum qualification");
}

#[test]
fn source_validation_runs_before_version_projection() {
    let typed = crate::parser::parser_text(
        r#"
        @version enum ApiVersion { v1, v2 };
        enum Channel { sms };
        @removed(ApiVersion::v2)
        union Retired switch(Channel) { case sms: string text; };
        "#,
    )
    .expect("the syntax tree preserves the bare label");
    let error = crate::pipeline::Pipeline::project_typed_ast_versions(
        typed,
        Default::default(),
        "retired-union.idl",
    )
    .expect_err("retiring a union cannot bypass source validation");
    assert!(error.to_string().contains("union 'Retired'"), "{error}");
    assert!(error.to_string().contains("case label 'sms'"), "{error}");
}

#[test]
fn renamed_enum_discriminators_populate_union_wire_tags_across_scopes() {
    let spec = lower(
        r#"
        enum RootKind { @rename("root-a") alpha, beta };
        typedef RootKind RootAlias;
        module delivery {
            @rename_all("kebab-case")
            enum Channel { sms_text, @name("mms-wire") mms_media, voice };
            typedef Channel Transport;
            typedef union Direct switch(Transport) {
                case Transport::sms_text:
                case ::RootAlias::alpha: string text;
                case Channel::mms_media: string media;
                case Channel::voice: string audio;
                default: string fallback;
            } DirectAlias;
            interface Api {
                enum State { @rename("on") active };
                union Nested switch(long) {
                    case 1: union Inner switch(State) {
                        case State::active: string value;
                    } inner;
                };
            };
        };
        "#,
    )
    .expect("renamed enum discriminators resolve");

    let serialized = serde_json::to_value(&spec).expect("serialize HIR");
    let direct_cases = &serialized[2]["ModuleDcl"]["definition"][2]["TypeDcl"]["TypedefDcl"]["ty"]
        ["ConstrTypeDcl"]["UnionDef"]["case"];
    assert_eq!(
        direct_cases[0]["wire_tags"],
        serde_json::json!(["sms-text", "root-a"])
    );
    assert_eq!(
        direct_cases[1]["wire_tags"],
        serde_json::json!(["mms-wire"])
    );
    assert!(direct_cases[2].get("wire_tags").is_none());
    assert!(direct_cases[3].get("wire_tags").is_none());

    let inner_cases = &serialized[2]["ModuleDcl"]["definition"][3]["InterfaceDcl"]["decl"]["InterfaceDef"]
        ["interface_body"][1]["TypeDcl"]["ConstrTypeDcl"]["UnionDef"]["case"][0]["element"]["ty"]["ConstrTypeDcl"]
        ["UnionDef"]["case"];
    assert_eq!(inner_cases[0]["wire_tags"], serde_json::json!(["on"]));
}

#[test]
fn versioned_projections_recompute_union_wire_tags_per_version() {
    let typed = crate::parser::parser_text(
        r#"
        @version enum V { v1, v2 };
        enum Kind {
            @removed(V::v2) @rename("kind-v1") alpha,
            @added(V::v2) @rename("kind-v2") alpha,
            beta
        };
        union U switch(Kind) {
            case Kind::alpha: string first;
            case Kind::beta: string second;
        };
        "#,
    )
    .expect("parse versioned renamed union");
    let projections = crate::pipeline::Pipeline::project_typed_ast_versions(
        typed,
        std::collections::HashMap::from([(
            crate::versioning::VERSION_LAYOUT_PROPERTY.into(),
            serde_json::json!(crate::versioning::LAYOUT_PER_VERSION),
        )]),
        "versioned-union.idl",
    )
    .expect("project versions");
    assert_eq!(projections.len(), 2);
    let union_wire_tags: Vec<serde_json::Value> = projections
        .iter()
        .map(|projection| match &projection.hir {
            crate::pipeline::ProjectedHir::Rpc(spec) => {
                let value = serde_json::to_value(spec).expect("serialize projected HIR");
                let cases = value
                    .as_array()
                    .expect("spec array")
                    .iter()
                    .find_map(|def| def.pointer("/ModuleDcl/definition"))
                    .and_then(serde_json::Value::as_array)
                    .expect("version module definitions")
                    .iter()
                    .find_map(|def| def.pointer("/TypeDcl/ConstrTypeDcl/UnionDef/case"))
                    .expect("projected union U cases");
                serde_json::json!([cases[0].get("wire_tags"), cases[1].get("wire_tags")])
            }
            other => panic!("expected Rpc projection, got {other:?}"),
        })
        .collect();
    assert_eq!(union_wire_tags[0], serde_json::json!([["kind-v1"], null]));
    assert_eq!(union_wire_tags[1], serde_json::json!([["kind-v2"], null]));
}

#[test]
fn union_wire_tags_handle_mixed_labels_array_typedefs_and_alias_cycles() {
    let spec = lower(
        r#"
        enum Kind { @rename("kind-a") alpha, beta };
        typedef Kind KindArr[3];
        module shadowed {
            typedef KindLoopA KindLoopB;
            typedef KindLoopB KindLoopA;
            typedef KindLoopA Kind;
            union CycleUnion switch(long) {
                case Kind::alpha: string cycle_case;
            };
        };
        union Mixed switch(Kind) {
            case Kind::alpha:
            case Kind::beta: string combined;
        };
        union ArrayAliasTest switch(long) {
            case KindArr::alpha: string should_not_resolve;
        };
        "#,
    )
    .expect("parse edge-case unions");
    let serialized = serde_json::to_value(&spec).expect("serialize HIR");
    let cycle_cases = &serialized[2]["ModuleDcl"]["definition"][3]["TypeDcl"]["ConstrTypeDcl"]["UnionDef"]
        ["case"];
    assert!(
        cycle_cases[0].get("wire_tags").is_none(),
        "cyclic local alias must not fall through to outer enum: {cycle_cases}"
    );
    let mixed_cases = &serialized[3]["TypeDcl"]["ConstrTypeDcl"]["UnionDef"]["case"];
    assert_eq!(
        mixed_cases[0]["wire_tags"],
        serde_json::json!(["kind-a", null])
    );
    let array_cases = &serialized[4]["TypeDcl"]["ConstrTypeDcl"]["UnionDef"]["case"];
    assert!(
        array_cases[0].get("wire_tags").is_none(),
        "array typedef must not be treated as enum alias: {array_cases}"
    );
}
