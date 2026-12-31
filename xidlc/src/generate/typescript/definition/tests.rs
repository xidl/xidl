use std::collections::HashMap;

use crate::generate::typescript::TypescriptRenderer;
use xidl_parser::hir;

use super::numeric_bounds::{ZodNumericBound, ZodNumericBounds};
use super::render_typescript;

#[test]
fn types_only_output_ignores_interface_rooted_references() {
    let typed = xidl_parser::parser::parser_text(
        r#"
        struct Payload { string id; };
        interface Api {
            ::Payload read(in ::Payload value, out ::Payload previous);
        };
        "#,
    )
    .expect("rooted interface IDL");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR");
    let mut renderer = TypescriptRenderer::new().expect("renderer");
    renderer.extend(&HashMap::new());
    let output = render_typescript(&spec, "scope", &renderer).expect("models only");
    assert!(!output.types.contains("$xidl_root"));
    assert!(!output.zod.contains("$xidl_root"));
}

#[test]
fn numeric_bound_projection_preserves_f64_boundary_semantics() {
    assert_eq!(
        ZodNumericBound::integer_lower(0),
        ZodNumericBound {
            value: "0".to_string(),
            exclusive: false,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_upper(9_007_199_254_740_991),
        ZodNumericBound {
            value: "9007199254740991".to_string(),
            exclusive: false,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_lower(9_007_199_254_740_993),
        ZodNumericBound {
            value: "9007199254740992".to_string(),
            exclusive: true,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_lower(9_007_199_254_740_995),
        ZodNumericBound {
            value: "9007199254740996".to_string(),
            exclusive: false,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_upper(9_007_199_254_740_993),
        ZodNumericBound {
            value: "9007199254740992".to_string(),
            exclusive: false,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_upper(9_007_199_254_740_995),
        ZodNumericBound {
            value: "9007199254740996".to_string(),
            exclusive: true,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_lower(i128::from(i64::MIN)),
        ZodNumericBound {
            value: "-9223372036854775808".to_string(),
            exclusive: false,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_lower(i128::from(i64::MIN) + 1),
        ZodNumericBound {
            value: "-9223372036854775808".to_string(),
            exclusive: true,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_upper(i128::from(i64::MAX)),
        ZodNumericBound {
            value: "9223372036854775808".to_string(),
            exclusive: true,
        }
    );
    assert_eq!(
        ZodNumericBound::integer_upper(i128::from(u64::MAX) - 1),
        ZodNumericBound {
            value: "18446744073709551616".to_string(),
            exclusive: true,
        }
    );
    assert_eq!(
        ZodNumericBound::float(-0.0),
        ZodNumericBound {
            value: "0".to_string(),
            exclusive: false,
        }
    );
    assert_eq!(
        ZodNumericBound::float(1.0),
        ZodNumericBound {
            value: "1".to_string(),
            exclusive: false,
        }
    );
    assert_eq!(
        ZodNumericBound::float(0.25),
        ZodNumericBound {
            value: "0.25".to_string(),
            exclusive: false,
        }
    );

    let mut constraints = hir::FieldConstraints::default();
    constraints.maximum = Some(serde_json::Number::from(100_u64));
    let (min_u32, max_u32) = ZodNumericBounds::for_integer(
        hir::IntegerKind::from_hir(&hir::IntegerType::U32),
        Some(&constraints),
    );
    assert_eq!(min_u32.value, "0");
    assert!(!min_u32.exclusive);
    assert_eq!(max_u32.value, "100");
    assert!(!max_u32.exclusive);
}

#[test]
fn model_zod_schemas_enforce_range_min_and_max_across_declarations() {
    let typed = xidl_parser::parser::parser_text(
        r#"
        const uint32 CAP = 50;
        typedef uint32 Count;
        typedef double Ratio;
        struct Base {
            @min(2) uint32 inherited_min;
        };
        struct BudgetConfig : Base {
            @range(min = 0, max = 100000) uint32 daily_budget;
            @min(5) @max(500) int32 limit;
            @max(CAP * 2) uint32 capped;
            @range(min = 0.0, max = 1.0) double ratio;
            @min(-1.5) float offset;
            @min(-10) @max(9007199254740991) int64 safe_signed;
            @max(18446744073709551614) uint64 cursor;
            @min(1) @max(100) Count count_alias;
            @optional @min(1) Count optional_count;
            @max(0.5) Ratio ratio_alias;
        };
        union Value switch (long) {
            case 0: @range(min = 1, max = 10) uint32 small;
            case 1: @min(0.0) @max(1.0) double fraction;
            case 2: @max(20) Count aliased;
        };
        enum Kind { A };
        @discriminator("kind")
        union Event switch (Kind) {
            case Kind::A: struct Retry { @range(min = 1, max = 5) uint8 attempts; } retry;
        };
        @http(429)
        exception RateLimited {
            @header("Retry-After") @range(min = 1, max = 3600) uint32 retry_after;
            @min(100) uint32 code;
        };
        "#,
    )
    .expect("constrained model IDL");
    let spec = xidl_parser::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR");
    let mut renderer = TypescriptRenderer::new().expect("renderer");
    renderer.extend(&HashMap::new());
    let output = render_typescript(&spec, "budget", &renderer).expect("render models");
    let zod = &output.zod;

    let budget_start = zod
        .find("export const BudgetConfigSchema =")
        .expect("BudgetConfigSchema definition");
    let budget_zod = &zod[budget_start..];
    assert!(
        budget_zod.contains(
            "inherited_min: z.number().min(2).max(4294967295).refine(Number.isInteger, \"expected an integer\")"
        ),
        "BudgetConfigSchema must retain inherited @min and primitive upper bound:\n{budget_zod}"
    );
    assert!(
        zod.contains(
            "daily_budget: z.number().min(0).max(100000).refine(Number.isInteger, \"expected an integer\")"
        ),
        "struct @range must intersect bounds:\n{zod}"
    );
    assert!(
        zod.contains(
            "limit: z.number().min(5).max(500).refine(Number.isInteger, \"expected an integer\")"
        ),
        "struct @min/@max must intersect bounds:\n{zod}"
    );
    assert!(
        zod.contains(
            "capped: z.number().min(0).max(100).refine(Number.isInteger, \"expected an integer\")"
        ),
        "single-sided @max with constant expr must retain uint32 lower bound:\n{zod}"
    );
    assert!(
        zod.contains("ratio: z.number().min(0).max(1)"),
        "float @range must render min/max:\n{zod}"
    );
    assert!(
        zod.contains("offset: z.number().min(-1.5)"),
        "single-sided float @min must render min only:\n{zod}"
    );
    assert!(
        zod.contains(
            "safe_signed: z.number().min(-10).max(9007199254740991).refine(Number.isInteger, \"expected an integer\")"
        ),
        "53-bit int64 upper bound must use inclusive max:\n{zod}"
    );
    assert!(
        zod.contains(
            "cursor: z.number().min(0).lt(18446744073709551616).refine(Number.isInteger, \"expected an integer\")"
        ),
        "unrepresentable 64-bit upper bound must stay exclusive lt(2^64):\n{zod}"
    );
    assert!(
        zod.contains("count_alias: CountSchema.min(1).max(100)"),
        "typedef alias field must narrow CountSchema:\n{zod}"
    );
    assert!(
        zod.contains(
            "optional_count: CountSchema.min(1).nullish().transform((value) => value ?? undefined)"
        ),
        "optional constrained alias must apply bounds before nullish normalization:\n{zod}"
    );
    assert!(
        zod.contains("ratio_alias: RatioSchema.max(0.5)"),
        "typedef float alias field must narrow RatioSchema:\n{zod}"
    );
    assert!(
        zod.contains(
            "data: z.number().min(1).max(10).refine(Number.isInteger, \"expected an integer\")"
        ) && zod.contains("data: z.number().min(0).max(1)")
            && zod.contains("data: CountSchema.max(20)"),
        "union arm bounds must render for primitives and aliases:\n{zod}"
    );
    assert!(
        zod.contains(
            "attempts: z.number().min(1).max(5).refine(Number.isInteger, \"expected an integer\")"
        ),
        "inline struct inside discriminated union must enforce bounds:\n{zod}"
    );
    assert!(
        zod.contains(
            "retry_after: z.number().min(1).max(3600).refine(Number.isInteger, \"expected an integer\")"
        ) && zod.contains(
            "code: z.number().min(100).max(4294967295).refine(Number.isInteger, \"expected an integer\")"
        ),
        "exception schema in models zod must enforce field bounds:\n{zod}"
    );
}
