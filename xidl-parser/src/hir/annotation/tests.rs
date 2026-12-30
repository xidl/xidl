use super::*;

#[test]
fn serialize_annotation_helpers_read_standard_param_forms() {
    let annotations = vec![
        Annotation::Rename {
            name: "wireName".to_string(),
        },
        Annotation::RenameAll {
            rule: RenameRule::CamelCase,
        },
    ];

    assert_eq!(field_rename(&annotations), Some("wireName".to_string()));
    assert_eq!(rename_all(&annotations), Some(RenameRule::CamelCase));
}

#[test]
fn normalize_annotation_params_supports_bare_raw_values() {
    let params = normalize_annotation_params(&AnnotationParams::Raw("\"camelCase\"".to_string()));
    assert_eq!(params.get("value").map(String::as_str), Some("camelCase"));
}

#[test]
fn effective_wire_name_applies_container_rename_all() {
    let container = vec![Annotation::RenameAll {
        rule: RenameRule::CamelCase,
    }];
    assert_eq!(
        effective_wire_name("user_id", &[], &container),
        "userId".to_string()
    );

    let explicit = vec![Annotation::Rename {
        name: "wireName".to_string(),
    }];
    assert_eq!(
        effective_wire_name("user_id", &explicit, &container),
        "wireName".to_string()
    );
}

#[test]
fn normalize_annotation_params_covers_raw_named_and_expr_forms() {
    let raw = AnnotationParams::Raw(
        r#"Name="wire,value", enabled='true', escaped="a\,b", bare"#.to_string(),
    );
    let normalized = normalize_annotation_params(&raw);
    assert_eq!(
        normalized.get("name").map(String::as_str),
        Some("wire,value")
    );
    assert_eq!(normalized.get("enabled").map(String::as_str), Some("true"));
    assert_eq!(normalized.get("escaped").map(String::as_str), Some("a,b"));
    assert_eq!(normalized.get("value").map(String::as_str), Some("bare"));

    let params = AnnotationParams::Params(vec![
        AnnotationParam {
            ident: "Named".to_string(),
            value: Some(ConstExpr::Literal(Literal::StringLiteral(
                "\"alias\"".to_string(),
            ))),
        },
        AnnotationParam {
            ident: "Missing".to_string(),
            value: None,
        },
    ]);
    let normalized = normalize_annotation_params(&params);
    assert_eq!(normalized.get("named").map(String::as_str), Some("alias"));
    assert_eq!(normalized.get("missing").map(String::as_str), Some(""));

    let positional = AnnotationParams::Positional(vec![
        ConstExpr::Literal(Literal::IntegerLiteral(IntegerLiteral("1".to_string()))),
        ConstExpr::Literal(Literal::IntegerLiteral(IntegerLiteral("2".to_string()))),
    ]);
    assert_eq!(
        normalize_annotation_params(&positional)
            .get("value")
            .map(String::as_str),
        Some("1, 2")
    );

    let const_expr = AnnotationParams::ConstExpr(ConstExpr::Literal(Literal::StringLiteral(
        "\"expr_value\"".to_string(),
    )));
    assert_eq!(
        normalize_annotation_params(&const_expr)
            .get("value")
            .map(String::as_str),
        Some("expr_value")
    );

    assert!(normalize_annotation_params(&AnnotationParams::Raw("   ".to_string())).is_empty());
}

#[test]
fn rename_rules_cover_supported_case_conversions() {
    use RenameRule::*;
    let cases = [
        (None, "User ID", "User ID", "None"),
        (LowerCase, "User ID", "userid", "lowercase"),
        (UpperCase, "User ID", "USERID", "UPPERCASE"),
        (PascalCase, "user_id", "UserId", "PascalCase"),
        (CamelCase, "user_id", "userId", "camelCase"),
        (SnakeCase, "User ID", "user_id", "snake_case"),
        (
            ScreamingSnakeCase,
            "User ID",
            "USER_ID",
            "SCREAMING_SNAKE_CASE",
        ),
        (KebabCase, "User ID", "user-id", "kebab-case"),
        (
            ScreamingKebabCase,
            "User ID",
            "USER-ID",
            "SCREAMING-KEBAB-CASE",
        ),
    ];

    for (rule, raw, expected, rendered) in cases {
        assert_eq!(rule.apply(raw), expected, "rule={rule:?} raw={raw}");
        assert_eq!(rule.as_str(), rendered);
        assert_eq!(rendered.parse::<RenameRule>(), Ok(rule));
    }

    let boundary_cases = [
        (SnakeCase, "user-id", "user_id"),
        (CamelCase, "user-id", "userId"),
        (PascalCase, "sha256-hash", "Sha256Hash"),
        (SnakeCase, "HTTPClient", "http_client"),
        (SnakeCase, "XMLHttpRequest", "xml_http_request"),
        (CamelCase, "HTTPClient", "httpClient"),
        (KebabCase, "HTTPClient", "http-client"),
        (SnakeCase, "userId", "user_id"),
        (KebabCase, "UserName", "user-name"),
        (ScreamingSnakeCase, "userId", "USER_ID"),
        (None, "", ""),
        (SnakeCase, "", ""),
        (CamelCase, "", ""),
        (PascalCase, "", ""),
        (SnakeCase, "123", "123"),
        (PascalCase, "123", "123"),
    ];
    for (rule, raw, expected) in boundary_cases {
        assert_eq!(rule.apply(raw), expected, "rule={rule:?} raw={raw}");
    }

    for fallback in ["", "unknown", " snake_case ", "Snake_Case"] {
        assert_eq!(fallback.parse::<RenameRule>(), Ok(None));
    }
    assert_eq!(
        "SCREAMINGSNAKECASE".parse::<RenameRule>(),
        Ok(ScreamingSnakeCase)
    );
}

#[test]
fn rename_rules_preserve_alphanumeric_tokens() {
    use RenameRule::*;
    let cases = [
        (None, "L3Decision", "L3Decision"),
        (SnakeCase, "sha256", "sha256"),
        (SnakeCase, "manifest_sha256", "manifest_sha256"),
        (SnakeCase, "settled_calls_30d", "settled_calls_30d"),
        (SnakeCase, "revenue_30d_credits", "revenue_30d_credits"),
        (SnakeCase, "is_utf8_text", "is_utf8_text"),
        (SnakeCase, "L0", "l0"),
        (SnakeCase, "L3Decision", "l3_decision"),
        (SnakeCase, "StaleP0", "stale_p0"),
        (SnakeCase, "base64Data", "base64_data"),
        (SnakeCase, "SHA256Hash", "sha256_hash"),
        (SnakeCase, "HTTP2Client", "http2_client"),
        (SnakeCase, "JSON2XML", "json2_xml"),
        (SnakeCase, "30dRevenue", "30d_revenue"),
        (SnakeCase, "30Days", "30_days"),
        (SnakeCase, "l3-decision", "l3_decision"),
        (ScreamingSnakeCase, "sha256", "SHA256"),
        (ScreamingSnakeCase, "L3", "L3"),
        (ScreamingSnakeCase, "L3Decision", "L3_DECISION"),
        (ScreamingSnakeCase, "settled_calls_30d", "SETTLED_CALLS_30D"),
        (KebabCase, "sha256", "sha256"),
        (KebabCase, "manifest_sha256", "manifest-sha256"),
        (KebabCase, "L3Decision", "l3-decision"),
        (KebabCase, "30Days", "30-days"),
        (ScreamingKebabCase, "sha256", "SHA256"),
        (ScreamingKebabCase, "L3Decision", "L3-DECISION"),
        (CamelCase, "manifest_sha256", "manifestSha256"),
        (CamelCase, "settled_calls_30d", "settledCalls30d"),
        (CamelCase, "30d_revenue", "30dRevenue"),
        (CamelCase, "L3Decision", "l3Decision"),
        (CamelCase, "JSON2XML", "json2Xml"),
        (PascalCase, "manifest_sha256", "ManifestSha256"),
        (PascalCase, "settled_calls_30d", "SettledCalls30d"),
        (PascalCase, "30d_revenue", "30dRevenue"),
        (PascalCase, "l3_decision", "L3Decision"),
        (PascalCase, "l3-decision", "L3Decision"),
        (LowerCase, "SHA256_Hash", "sha256hash"),
        (UpperCase, "sha256_hash", "SHA256HASH"),
    ];

    for (rule, raw, expected) in cases {
        assert_eq!(rule.apply(raw), expected, "rule={rule:?} raw={raw}");
    }

    let container = vec![Annotation::RenameAll { rule: SnakeCase }];
    assert_eq!(effective_wire_name("sha256", &[], &container), "sha256");
    assert_eq!(
        effective_wire_name("settled_calls_30d", &[], &container),
        "settled_calls_30d"
    );
    assert_eq!(
        effective_wire_name("L3Decision", &[], &container),
        "l3_decision"
    );
    assert_eq!(
        effective_wire_name("HTTP2Client", &[], &container),
        "http2_client"
    );
    let explicit = vec![Annotation::Rename {
        name: "custom_l3".to_string(),
    }];
    assert_eq!(
        effective_wire_name("L3Decision", &explicit, &container),
        "custom_l3"
    );
}

#[test]
fn render_annotation_const_expr_covers_literals_and_operators() {
    let scoped = ConstExpr::ScopedName(ScopedName {
        name: vec!["pkg".to_string(), "Value".to_string()],
        is_root: true,
    });
    assert_eq!(scoped.render_annotation(), "::pkg::Value");

    let literals = [
        (
            Literal::FloatingPtLiteral(FloatingPtLiteral {
                sign: Some(IntegerSign::Minus),
                integer: DecNumber("12".to_string()),
                fraction: DecNumber("34".to_string()),
            }),
            "-12.34",
        ),
        (Literal::CharLiteral("'c'".to_string()), "'c'"),
        (Literal::WideCharacterLiteral("L'c'".to_string()), "L'c'"),
        (Literal::WideStringLiteral("L\"s\"".to_string()), "L\"s\""),
        (Literal::BooleanLiteral(true), "true"),
    ];
    for (literal, expected) in literals {
        assert_eq!(ConstExpr::Literal(literal).render_annotation(), expected);
    }

    let one = ConstExpr::Literal(Literal::IntegerLiteral(IntegerLiteral("1".to_string())));
    let two = ConstExpr::Literal(Literal::IntegerLiteral(IntegerLiteral("2".to_string())));
    assert_eq!(
        ConstExpr::UnaryExpr(UnaryOperator::Not, Box::new(one.clone()),).render_annotation(),
        "(~1)"
    );

    let operators = [
        (BinaryOperator::Or, "(1 | 2)"),
        (BinaryOperator::Xor, "(1 ^ 2)"),
        (BinaryOperator::And, "(1 & 2)"),
        (BinaryOperator::LeftShift, "(1 << 2)"),
        (BinaryOperator::RightShift, "(1 >> 2)"),
        (BinaryOperator::Add, "(1 + 2)"),
        (BinaryOperator::Sub, "(1 - 2)"),
        (BinaryOperator::Mult, "(1 * 2)"),
        (BinaryOperator::Div, "(1 / 2)"),
        (BinaryOperator::Mod, "(1 % 2)"),
    ];
    for (operator, expected) in operators {
        assert_eq!(
            ConstExpr::BinaryExpr(operator, Box::new(one.clone()), Box::new(two.clone()),)
                .render_annotation(),
            expected
        );
    }
}

#[test]
fn annotation_from_typed_ast_recognizes_builtin_aliases_and_extras() {
    fn raw_builtin(name: &str, raw: &str) -> crate::typed_ast::AnnotationAppl {
        crate::typed_ast::AnnotationAppl {
            span: None,
            name: crate::typed_ast::AnnotationName::Builtin(name.to_string()),
            params: Some(crate::typed_ast::AnnotationParams::Raw(raw.to_string())),
            builtin: None,
            is_extend: false,
            extra: Vec::new(),
        }
    }

    assert!(matches!(
        Annotation::from(raw_builtin("rename", r#""wire""#)),
        Annotation::Rename { name } if name == "wire"
    ));
    assert!(matches!(
        Annotation::from(raw_builtin("name", r#"name="alias""#)),
        Annotation::Rename { name } if name == "alias"
    ));
    assert!(matches!(
        Annotation::from(raw_builtin("rename_all", r#"rule="snake_case""#)),
        Annotation::RenameAll {
            rule: RenameRule::SnakeCase
        }
    ));
    assert!(matches!(
        Annotation::from(raw_builtin("skip", "")),
        Annotation::Skip
    ));

    let expanded = expand_annotations(vec![crate::typed_ast::AnnotationAppl {
        span: None,
        name: crate::typed_ast::AnnotationName::Builtin("outer".to_string()),
        params: None,
        builtin: None,
        is_extend: false,
        extra: vec![raw_builtin("skip", "")],
    }]);
    assert_eq!(expanded.len(), 2);
    assert!(matches!(
        &expanded[0],
        Annotation::Builtin { name, params: None } if name == "outer"
    ));
    assert!(matches!(&expanded[1], Annotation::Skip));
    assert!(is_skipped(&expanded));
}

#[test]
fn annotation_metadata_helpers_cover_builtin_scoped_and_other_variants() {
    let builtin = Annotation::Builtin {
        name: "produce".to_string(),
        params: Some(AnnotationParams::Raw(r#""application/json""#.to_string())),
    };
    assert_eq!(annotation_name(&builtin), Some("produce"));
    assert!(matches!(
        annotation_params(&builtin),
        Some(AnnotationParams::Raw(raw)) if raw == r#""application/json""#
    ));

    let scoped = Annotation::ScopedName {
        name: ScopedName {
            name: vec!["idl".to_string(), "custom".to_string()],
            is_root: false,
        },
        params: Some(AnnotationParams::Raw("enabled=true".to_string())),
    };
    assert_eq!(annotation_name(&scoped), Some("custom"));
    assert!(matches!(
        annotation_params(&scoped),
        Some(AnnotationParams::Raw(raw)) if raw == "enabled=true"
    ));

    assert_eq!(annotation_name(&Annotation::Skip), None);
    assert!(annotation_params(&Annotation::Skip).is_none());
    assert_eq!(
        annotation_id_value(&[Annotation::Id {
            value: "42".to_string()
        }]),
        Some(42)
    );
    assert_eq!(
        annotation_id_value(&[
            Annotation::Id {
                value: "bad".to_string()
            },
            Annotation::Id {
                value: "7".to_string()
            },
        ]),
        Some(7)
    );
    for invalid in ["bad", "-1", "4294967296"] {
        assert_eq!(
            annotation_id_value(&[Annotation::Id {
                value: invalid.to_string()
            }]),
            None,
            "invalid id={invalid}"
        );
    }
    assert_eq!(
        effective_wire_name("raw_name", &[], &[]),
        "raw_name".to_string()
    );
}
