use super::parse;
use serde_json::Value;

#[test]
fn string_bounds_resolve_in_the_declaring_scope_and_validate_defaults() {
    let spec = parse(
        r#"
        const long LIMIT = 7;
        module billing {
            const long LIMIT = 3;
            typedef string<LIMIT> Label;
            typedef wstring<LIMIT + 1> WideLabel;
            const string<LIMIT> DEFAULT_LABEL = "a😀b";
            struct Limits {
                @default(DEFAULT_LABEL) Label name;
                @default("😀🚀") WideLabel wide;
                map<string<LIMIT>, wstring<LIMIT / 1>, LIMIT> labels;
            };
        };
    "#,
    )
    .expect("string and wstring bounds resolve in lexical scope");
    let value = serde_json::to_value(&spec).unwrap();
    let module = &value[1]["ModuleDcl"]["definition"];
    assert_eq!(
        module[1]["TypeDcl"]["TypedefDcl"]["ty"]["TypeSpec"]["StringType"]["bound"]["Literal"]["IntegerLiteral"],
        "3"
    );
    assert_eq!(
        module[2]["TypeDcl"]["TypedefDcl"]["ty"]["TypeSpec"]["WideStringType"]["bound"]["Literal"]
            ["IntegerLiteral"],
        "4"
    );
    assert_eq!(
        module[3]["ConstDcl"]["ty"]["StringType"]["bound"]["Literal"]["IntegerLiteral"],
        "3"
    );

    let crate::hir::Definition::ModuleDcl(billing) = &spec.0[1] else {
        panic!("billing module");
    };
    let (crate::hir::Definition::TypeDcl(crate::hir::TypeDcl::ConstrTypeDcl(
        crate::hir::ConstrTypeDcl::StructDcl(limits),
    ))
    | crate::hir::Definition::ConstrTypeDcl(crate::hir::ConstrTypeDcl::StructDcl(limits))) =
        &billing.definition[4]
    else {
        panic!("Limits struct");
    };
    assert_eq!(
        limits.member[0]
            .constraints
            .as_deref()
            .and_then(|c| c.default.as_ref()),
        Some(&Value::String("a😀b".into()))
    );
    assert_eq!(
        limits.member[1]
            .constraints
            .as_deref()
            .and_then(|c| c.default.as_ref()),
        Some(&Value::String("😀🚀".into()))
    );
    let crate::hir::TypeSpec::MapType(labels) = &limits.member[2].ty else {
        panic!("labels map");
    };
    let crate::hir::TypeSpec::StringType(key) = labels.key.as_ref() else {
        panic!("bounded string key");
    };
    assert_eq!(
        crate::hir::const_expr_to_i64(&key.bound.as_ref().unwrap().0),
        Some(3)
    );
    let crate::hir::TypeSpec::WideStringType(val) = labels.value.as_ref() else {
        panic!("bounded wstring value");
    };
    assert_eq!(
        crate::hir::const_expr_to_i64(&val.bound.as_ref().unwrap().0),
        Some(3)
    );
    assert_eq!(
        crate::hir::const_expr_to_i64(&labels.len.as_ref().unwrap().0),
        Some(3)
    );

    for (bound, reason) in [
        ("0", "must be positive"),
        ("-1", "must be positive"),
        ("1 / 0", "invalid or overflows"),
        ("9223372036854775807 + 1", "supported dimension range"),
        ("missing", "does not resolve"),
    ] {
        let source = format!("typedef string<{bound}> Name;");
        let error = parse(&source)
            .expect_err("invalid string bound")
            .to_string();
        assert!(
            error.contains("string bound") && error.contains(reason),
            "{source}: {error}"
        );

        let wide_source = format!("typedef wstring<{bound}> WideName;");
        let wide_error = parse(&wide_source)
            .expect_err("invalid wstring bound")
            .to_string();
        assert!(
            wide_error.contains("wstring bound") && wide_error.contains(reason),
            "{wide_source}: {wide_error}"
        );
    }

    for (source, expected) in [
        (
            r#"struct Bad { @default("a😀bc") string<3> name; };"#,
            "@default string length 4 exceeds maximum 3",
        ),
        (
            r#"struct Bad { @default("😀🚀!") wstring<2> wide; };"#,
            "@default string length 3 exceeds maximum 2",
        ),
        (
            r#"typedef string<3> Label; struct Bad { @default("abcd") Label name; };"#,
            "@default string length 4 exceeds maximum 3",
        ),
        (
            r#"const string<4> LONG = "abcd"; struct Bad { @default(LONG) string<3> name; };"#,
            "@default string length 4 exceeds maximum 3",
        ),
    ] {
        let overflow = parse(source)
            .expect_err("default exceeding string bound")
            .to_string();
        assert!(overflow.contains(expected), "{source}: {overflow}");
    }
}
