use super::*;
use crate::parser::FsIncludeResolver;
use crate::pipeline::{CompileOptions, DiagnoseOptions, Pipeline, ProjectedHir};
use crate::versioning::{LAYOUT_PER_VERSION, VERSION_LAYOUT_PROPERTY};
use std::collections::HashMap;

fn options() -> CompileOptions {
    CompileOptions::new(
        "wire.idl",
        HashMap::from([(
            VERSION_LAYOUT_PROPERTY.into(),
            serde_json::json!(LAYOUT_PER_VERSION),
        )]),
    )
}

#[test]
fn object_boundaries_follow_lexical_aliases_inheritance_and_promotion() {
    let source = r#"
        module models {
            struct Detail { @rename("wire") string value; @skip string kind; };
            typedef Detail Nested;
            @rename_all("camelCase") struct Base { string base_id; @flatten Nested nested; };
        };
        struct Nested { string kind; };
        @extensibility(FINAL) struct Item : models::Base { Nested ordinary; };
        typedef Item Payload;
        @discriminator("kind") union Event switch(long) {
            case 1: case 2: Payload item;
            default: Payload fallback;
        };
        @appendable struct Other { @flatten Item data; };
        typedef map<string, long> Numbers;
        struct Extra { @flatten Numbers numbers; };
    "#;
    let compiled = Pipeline::compile_source(source, options(), &mut FsIncludeResolver).unwrap();
    let ProjectedHir::Rpc(spec) = &compiled.projections[0].hir else {
        unreachable!()
    };
    let shapes = WireShapes::new(spec);
    assert_eq!(
        shapes.requirements().collect::<Vec<_>>(),
        [
            ("Event", WireRequirement::InternalTag),
            ("Item", WireRequirement::ClosedObject)
        ]
    );
    assert_eq!(
        shapes.object("Missing").unwrap_err(),
        ShapeError::UnresolvedType("Missing".into())
    );
    assert_eq!(
        shapes.object("Numbers").unwrap_err(),
        ShapeError::MapPayload
    );
    let payload = shapes.object("Payload").unwrap();
    assert_eq!(payload.fields["wire"].origin.path, "models::Detail");
    assert_eq!(payload.fields["baseId"].origin.path, "models::Base");
    assert!(matches!(
        payload.fields["ordinary"].owner_rule,
        RemainingKeys::Reject
    ));
    assert_eq!(
        payload.fields.into_keys().collect::<Vec<_>>(),
        ["baseId", "ordinary", "wire"]
    );
    assert!(matches!(payload.remaining, RemainingKeys::Reject));
    assert!(matches!(
        shapes.object("Other").unwrap().remaining,
        RemainingKeys::Ignore
    ));
    assert!(matches!(
        shapes.object("Extra").unwrap().remaining,
        RemainingKeys::Collect(WireValue::Local(hir::TypeSpec::IntegerType(_)))
    ));
    let diagnostics = Pipeline::diagnose_source(
        source,
        DiagnoseOptions::new("wire.idl"),
        &mut FsIncludeResolver,
    );
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.as_slice());
}

#[test]
fn final_only_closes_the_keys_present_in_each_version() {
    let source = r#"
        @version enum V { v1, v2 };
        @final struct Rule {
            @removed(V::v2) string pattern;
            @added(V::v2) sequence<string> patterns;
        };
    "#;
    let compiled = Pipeline::compile_source(source, options(), &mut FsIncludeResolver).unwrap();
    assert_eq!(compiled.projections.len(), 2);
    for (projection, key) in compiled.projections.iter().zip(["pattern", "patterns"]) {
        let ProjectedHir::Rpc(spec) = &projection.hir else {
            unreachable!()
        };
        let shapes = WireShapes::new(spec);
        let (path, requirement) = shapes.requirements().next().unwrap();
        assert_eq!(requirement, WireRequirement::ClosedObject);
        assert_eq!(
            shapes
                .object(path)
                .unwrap()
                .fields
                .into_keys()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([key.to_owned()])
        );
    }
}

#[test]
fn lint_and_generation_reject_the_same_invalid_shapes() {
    let union = |headers: &str, case: &str| {
        format!(
            r#"{headers} @discriminator("kind") union Event switch(long) {{ case 1: {case}; }};"#
        )
    };
    let mut invalid = vec![
        (union("", "string text"), "expected a struct"),
        ("struct Test { @final string key; };".into(), "@final is not allowed"),
        ("@final struct Test {}; struct Test {};".into(), "ambiguous struct 'Test'"),
        (union("struct A {}; typedef Missing A;", "A item"), "ambiguous type 'A'"),
        (union("struct Base { string kind; };", "struct Body : Base {} item"), "collides with @discriminator"),
        (union("struct A {}; typedef A Array[2];", "Array item"), "is an array"),
        ("@final struct Item { @flatten Missing child; };".into(), "unresolved struct 'Missing'"),
        (r#"@discriminator("kind") union Event;"#.into(), "complete union"),
        ("@final struct Item;".into(), "complete struct"),
        (union("struct A {};", "A items[2]"), "array"),
        (union("typedef Missing Alias;", "Alias item"), "unresolved struct 'Missing'"),
        (union("typedef B A; typedef A B;", "A item"), "cyclic typedef"),
        (union(r#"struct Base { @rename("kind") string k; }; struct A : Base {};"#, "A item"), "case 'item' has a wire key 'kind'"),
        (union("struct B { string kind; }; struct A { @flatten B b; };", "A item"), "collides with @discriminator"),
        (union("struct B { string id; }; struct A { @flatten B b; string id; };", "A item"), "duplicate wire key 'id'"),
        (union("struct A { @flatten A a; };", "A item"), "cyclic @flatten"),
        (union("struct A { @flatten map<string,string> a, b; };", "A item"), "multiple catch-all"),
        (union(r#"struct A {}; @discriminator("other")"#, "A item"), "duplicate @discriminator"),
        (union("@version enum V { v1, v2 }; struct A { @added(V::v2) string kind; };", "A item"), "version 'v2'"),
        (r#"@discriminator("kind") struct Item {};"#.into(), "not allowed on Struct"),
        (r#"@discriminator("kind") @http union Event switch(ContentType) { case ContentType::Json: string text; };"#.into(), "cannot be combined with @http"),
        (r#"enum Kind { @rename("default") A, B }; struct Item {};
           @discriminator("kind") union Event switch(Kind) { case Kind::A: Item a; default: Item b; };"#.into(), "ambiguous wire tag 'default'"),
        ("@final @mutable struct Item {};".into(), "conflicting extensibility"),
        ("@final struct Item { @flatten map<string,string> rest; };".into(), "@final conflicts with catch-all"),
        ("struct Child { @flatten map<string,string> rest; }; @extensibility(FINAL) struct Item { @flatten Child child; };".into(), "@final conflicts with catch-all"),
    ];
    for (args, hint) in [
        ("", "exactly one value"),
        ("(123)", "string literal"),
        (r#"("  ")"#, "nonempty member name"),
    ] {
        invalid.push((format!("struct A {{}}; @discriminator{args} union Event switch(long) {{ case 1: A item; }};"), hint));
    }
    for (source, hint) in invalid {
        let lint = Pipeline::diagnose_source(
            &source,
            DiagnoseOptions::new("wire.idl"),
            &mut FsIncludeResolver,
        );
        let err = Pipeline::compile_source(&source, options(), &mut FsIncludeResolver)
            .expect_err(&source);
        assert!(
            lint.has_errors() && lint.as_slice().iter().any(|d| d.message.contains(hint)),
            "{source}: {:?}",
            lint.as_slice()
        );
        assert!(err.to_string().contains(hint), "{source}: {err}");
    }
}

#[test]
fn projected_imports_have_the_same_keys_in_lint_generation_and_version_maps() {
    use crate::parser::parser_text;
    use crate::semantic::Analysis;

    let model = Pipeline::lower_spec_default(
        parser_text(r#"struct Info { @rename("kind") string category; };"#).unwrap(),
    )
    .unwrap();
    let exports = WireShapes::new(&model).exports(WireDocument {
        unit: "models".into(),
        version: None,
    });
    let mut options = options().with_version_map(false);
    options.properties.insert(
        IMPORT_PROPERTY.into(),
        serde_json::json!([{"prefix": "models", "wire_shapes": exports}]),
    );
    let analysis = Analysis::from_properties(&options.properties).unwrap();
    let source = r#"
        @version enum V { v1, v2 };
        @final struct Owner { @flatten models::Info info; };
        @discriminator("tag") union Message switch(long) { case 1: models::Info info; };
    "#;
    let compiled =
        Pipeline::compile_source(source, options.clone(), &mut FsIncludeResolver).unwrap();
    assert_eq!(compiled.version_map.unwrap().steps.len(), 1);

    for (source, reason) in [
        (
            source.replace("tag", "kind"),
            "collides with @discriminator",
        ),
        (
            source.replace("Owner {", "Owner { string kind;"),
            "duplicate wire key 'kind'",
        ),
    ] {
        let lint = analysis.diagnose_typed_ast(
            parser_text(&source).unwrap(),
            DiagnoseOptions::new("wire.idl"),
            &mut FsIncludeResolver,
        );
        assert!(
            lint.as_slice().iter().any(|d| d.message.contains(reason)),
            "{lint:?}"
        );
        let error =
            Pipeline::compile_source(&source, options.clone(), &mut FsIncludeResolver).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
}
