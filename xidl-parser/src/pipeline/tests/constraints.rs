use super::*;
use crate::error::ParserResult;
use serde_json::json;

#[test]
fn field_constraints_are_evaluated_once_in_their_lexical_scope() -> ParserResult<()> {
    let source = r#"
        const uint32 CAP = 1;
        module demo {
            const uint32 CAP = 12;
            typedef uint32 Count;
            typedef Count Limit;
            interface Items {
                @get(path = "/items")
                void list(@query @optional @range(min = 1, max = CAP * 2)
                          @min(2) @max(20) @default(CAP) Limit limit, @header string trace);
            };
        };
    "#;
    let typed = crate::parser::parser_text(source)?;
    let spec = Pipeline::lower_spec_default(typed)?;
    let document = crate::rest_hir::project(&spec)?;
    let params = &document.interfaces[0].operations[0].signature.params;
    let data = serde_json::to_value(params).map_err(|err| ParseError::Message(err.to_string()))?;
    assert_eq!(
        data[0]["constraints"],
        json!({"minimum": 2, "maximum": 20, "default": 12})
    );
    assert!(data[1].get("constraints").is_none());
    let restored: Vec<crate::rest_hir::HttpSignatureParam> =
        serde_json::from_value(data).map_err(|err| ParseError::Message(err.to_string()))?;
    assert!(restored[1].constraints.is_none());
    Ok(())
}

#[test]
fn full_diagnostics_and_compilation_reject_invalid_field_contracts() {
    for (declaration, message) in [
        (
            "@range(min = 9, max = 1) int32",
            "minimum 9 exceeds maximum 1",
        ),
        ("@min(10) @max(9) uint32", "minimum 10 exceeds maximum 9"),
        (
            "@range(min = 2, max = 4) @min(5) int8",
            "minimum 5 exceeds maximum 4",
        ),
        (
            "@range(min = 2, max = 4) @max(1) int8",
            "minimum 2 exceeds maximum 1",
        ),
        ("@min(-1) uint32", "outside the integer range"),
        ("@max(256) uint8", "outside the integer range"),
        ("@min(-129) int8", "outside the integer range"),
        ("@max(3.5) int32", "not an integer"),
        ("@max(1) string", "expected a numeric"),
        ("@range(min = 1, max = 2) boolean", "expected a numeric"),
        ("@min(1) sequence<int32>", "expected a numeric"),
        ("@min(1) Color", "expected a numeric"),
        ("@max(3) Record", "expected a numeric"),
        ("@default(128) int8", "outside the integer range"),
        (
            "@default(0) @range(min = 1, max = 2) uint32",
            "below minimum",
        ),
        ("@default(1.5) @max(1.25) double", "exceeds maximum"),
        ("@default(1.0 / 0.0) double", "finite number"),
        ("@default(1) string", "string literal"),
        (r#"@default("\q") string"#, "invalid IDL string literal"),
        (r#"@default("\000") string"#, "null character"),
        (
            r#"@default(L"\uD800") wstring"#,
            "invalid IDL string literal",
        ),
        ("@default(1) boolean", "boolean literal"),
        ("@default(UNKNOWN) Color", "unknown enumerator"),
        ("@default(Other::RED) Color", "does not belong"),
        ("@default(1) Color", "expected an enum member"),
        ("@default(1) Record", "expected a scalar"),
    ] {
        let source = format!(
            "enum Color {{ RED }}; enum Other {{ RED }}; struct Record {{ string id; }};
             struct Request {{ {declaration} field; }};"
        );
        let bag = Pipeline::diagnose_source(
            &source,
            DiagnoseOptions::new("contract.idl"),
            &mut FsIncludeResolver,
        );
        assert!(
            bag.as_slice()
                .iter()
                .any(|item| item.code == DiagnosticCode::SemanticError
                    && item.message.contains("Request::field")
                    && item.message.contains(message)),
            "{declaration}: {:?}",
            bag.as_slice()
        );
        let options = CompileOptions::new("contract.idl", HashMap::new());
        assert!(Pipeline::compile_source(&source, options, &mut FsIncludeResolver).is_err());
    }
}

#[test]
fn diagnostics_collect_independent_errors_across_declarations() {
    let source = r#"
        typedef uint8 Byte;
        @http(400) exception Failure { @max(256) Byte code; };
        union Event switch (long) { case 0: @min(2) @default(1) int32 number; };
        interface Items {
            @get(path = "/items")
            void list(@query @optional @range(min = 1, max = 0) uint32 limit);
        };
    "#;
    let bag = Pipeline::diagnose_source(
        source,
        DiagnoseOptions::new("contracts.idl"),
        &mut FsIncludeResolver,
    );
    for field in ["Failure::code", "Event::number", "Items::list::limit"] {
        assert!(
            bag.as_slice()
                .iter()
                .any(|item| item.message.contains(field)),
            "{:?}",
            bag.as_slice()
        );
    }
}

#[test]
fn defaults_keep_declared_precision_and_constant_types() -> ParserResult<()> {
    let source = r#"
        const boolean ENABLED = TRUE;
        const string NAME = "compact";
        const double HALF = 0.5;
        struct Limits {
            @min(-4000000000) @default(-3000000000) int64 start;
            @min(18446744073709551613) @default(18446744073709551614) uint64 end;
            @min(-1.5) @max(HALF * 2.0) @default(HALF) double ratio;
            @default(ENABLED) boolean enabled;
            @default(NAME) string name;
        };
    "#;
    let spec = Pipeline::lower_spec_default(crate::parser::parser_text(source)?)?;
    let data = serde_json::to_value(spec).map_err(|err| ParseError::Message(err.to_string()))?;
    let fields = &data[3]["TypeDcl"]["ConstrTypeDcl"]["StructDcl"]["member"];
    assert_eq!(fields[0]["constraints"]["minimum"], -4_000_000_000_i64);
    assert_eq!(fields[1]["constraints"]["default"], u64::MAX - 1);
    assert_eq!(
        fields[2]["constraints"],
        json!({"minimum":-1.5,"maximum":1.0,"default":0.5})
    );
    assert_eq!(fields[3]["constraints"]["default"], true);
    assert_eq!(fields[4]["constraints"]["default"], "compact");
    Ok(())
}

#[test]
fn versioned_constraints_keep_absolute_references() -> ParserResult<()> {
    let source = r#"
        @version enum V { v1, v2 };
        const uint32 CAP = 12;
        enum Shade { RED };
        module demo {
            const uint32 CAP = 1;
            struct Item { @max(::CAP) @default(12) uint32 count; };
            union Result switch (long) { case 0: @default(::Shade::RED) Shade color; };
            interface Items { void list(@max(::CAP) @default(12) uint32 limit); };
        };
    "#;
    let options = CompileOptions::new("versioned.idl", HashMap::new());
    Pipeline::compile_source(source, options, &mut FsIncludeResolver)?;
    Ok(())
}

#[test]
fn string_defaults_decode_idl_escapes_once() -> ParserResult<()> {
    let source = r#"
        const string LETTER = "\101";
        const wstring WIDE = L"\u03BC";
        struct Labels {
            @default("\x41") string hex_value;
            @default("\101") string octal_value;
            @default("\a") string alert_value;
            @default(L"\u03BC\x41") wstring wide_value;
            @default(LETTER) string named;
            @default(WIDE) wstring named_wide;
            @default("\\x41\"\'\?\b\f\n\r\t\v") string mixed;
        };
    "#;
    let spec = Pipeline::lower_spec_default(crate::parser::parser_text(source)?)?;
    let data = serde_json::to_value(spec).map_err(|err| ParseError::Message(err.to_string()))?;
    let fields = &data[2]["TypeDcl"]["ConstrTypeDcl"]["StructDcl"]["member"];
    for (index, expected) in [
        "A",
        "A",
        "\x07",
        "μA",
        "A",
        "μ",
        "\\x41\"'?\x08\x0c\n\r\t\x0b",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(fields[index]["constraints"]["default"], *expected);
    }
    Ok(())
}

#[test]
fn float_constraints_use_the_constant_declaration_scope() -> ParserResult<()> {
    let source = r#"
        module limits {
            typedef double Ratio;
            typedef Ratio Fraction;
            const Fraction HALF = 0.5;
            const Ratio WHOLE = HALF * 2.0;
        };
        typedef long Ratio;
        struct Scale {
            @min(limits::HALF) @max(limits::WHOLE) @default(limits::HALF) double value;
        };
    "#;
    let spec = Pipeline::lower_spec_default(crate::parser::parser_text(source)?)?;
    let data = serde_json::to_value(spec).map_err(|err| ParseError::Message(err.to_string()))?;
    let fields = &data[2]["TypeDcl"]["ConstrTypeDcl"]["StructDcl"]["member"];
    assert_eq!(
        fields[0]["constraints"],
        json!({"minimum":0.5, "maximum":1.0, "default":0.5})
    );
    Ok(())
}

#[test]
fn exception_member_constraints_reach_rest_hir() -> ParserResult<()> {
    let source = r#"
        @http(429)
        exception RateLimited {
            @header("Retry-After") @range(min = 1, max = 3600) uint32 retry_after;
            @cookie("x_bucket") @min(0) @max(10) uint8 bucket;
            @range(min = 100, max = 999) uint32 code;
            string reason;
        };
        interface Items {
            @get(path = "/items")
            void list() raises (RateLimited);
        };
    "#;
    let typed = crate::parser::parser_text(source)?;
    let spec = Pipeline::lower_spec_default(typed)?;
    let document = crate::rest_hir::project(&spec)?;
    let exception = &document.document.exceptions[0];
    let serialized =
        serde_json::to_value(exception).map_err(|err| ParseError::Message(err.to_string()))?;
    assert_eq!(
        serialized["headers"][0]["constraints"],
        json!({"minimum": 1, "maximum": 3600})
    );
    assert_eq!(
        serialized["cookies"][0]["constraints"],
        json!({"minimum": 0, "maximum": 10})
    );
    assert_eq!(
        serialized["body"][0]["constraints"],
        json!({"minimum": 100, "maximum": 999})
    );
    assert!(serialized["body"][1].get("constraints").is_none());
    let restored: crate::rest_hir::HttpException =
        serde_json::from_value(serialized).map_err(|err| ParseError::Message(err.to_string()))?;
    assert!(restored.body[1].constraints.is_none());
    assert_eq!(
        restored.headers[0]
            .constraints
            .as_deref()
            .and_then(|value| value.maximum.as_ref())
            .and_then(serde_json::Number::as_u64),
        Some(3600)
    );
    Ok(())
}
