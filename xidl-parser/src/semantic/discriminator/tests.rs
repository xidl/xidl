use crate::parser::FsIncludeResolver;
use crate::pipeline::{CompileOptions, DiagnoseOptions, Pipeline};

#[test]
fn discriminator_requires_an_ordinary_union_with_distinct_struct_fields() {
    let union = |decl: &str, field: &str| {
        format!(r#"{decl} @discriminator("kind") union Rule switch(long) {{ case 1: {field}; }};"#)
    };
    let collision = "collides with @discriminator";
    for (source, hint) in [
        (r#"@discriminator("kind") struct Item {};"#.into(), "not allowed"),
        (r#"@discriminator("kind") union Rule;"#.into(), "complete union"),
        (r#"@discriminator("  ") union Rule switch(long) { case 1: string text; };"#.into(), "nonempty"),
        (r#"@discriminator("kind") @http union Rule switch(ContentType) { case ContentType::Json: string text; };"#.into(), "cannot be combined"),
        (union(r#"struct Item {}; @discriminator("id")"#, "Item item"), "duplicate @discriminator"),
        (union("", "string text"), "struct payload"),
        (union("struct Item {};", "Item items[2]"), "struct payload"),
        (union("struct Item { string kind; };", "Item item"), collision),
        (union(r#"struct Base { @rename("kind") string name; }; struct Item : Base {};"#, "Item item"), collision),
        (union("struct Info { string kind; }; typedef Info Details; struct Item { @flatten Details info; };", "Item item"), collision),
    ] {
        let lint = Pipeline::diagnose_source(&source, DiagnoseOptions::new("test.idl"), &mut FsIncludeResolver);
        assert!(lint.as_slice().iter().any(|d| d.message.contains(hint)), "{source}: {:?}", lint.as_slice());
        let error = Pipeline::compile_source(&source, CompileOptions::new("test.idl", Default::default()), &mut FsIncludeResolver).unwrap_err();
        assert!(error.to_string().contains(hint), "{source}: {error}");
    }
}

#[test]
fn nested_and_renamed_away_keys_are_not_promoted() {
    let source = r#"
        struct Info { string kind; };
        struct Item { Info nested; @rename("original") string kind; };
        typedef Item Payload;
        @discriminator("kind") union Rule switch(long) { case 1: Payload item; };
    "#;
    Pipeline::compile_source(
        source,
        CompileOptions::new("test.idl", Default::default()),
        &mut FsIncludeResolver,
    )
    .unwrap();
}
