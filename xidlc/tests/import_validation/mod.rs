use super::{generate, write};

#[test]
fn discriminator_checks_promoted_keys_across_imports() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app.idl");
    write(
        &root.path().join("fields.idl"),
        r#"
        struct Base { @rename("kind") string source; };
        struct Fields : Base {};
    "#,
    );
    write(
        &root.path().join("middle.idl"),
        r#"
        import "fields.idl";
        struct Wrapper { @flatten fields::Fields fields; };
    "#,
    );
    let source = r#"
        import "middle.idl";
        @discriminator("kind") union Rule switch(long) { case 1: middle::Wrapper item; };
    "#;
    write(&app, source);
    let out = root.path().join("out");
    let error = generate("hir", &out, vec![app.clone()]).expect_err("inherited tag conflict");
    assert!(error.contains("wire key 'kind'"), "{error}");
    write(&app, &source.replace("kind", "tag"));
    generate("hir", &out, vec![app]).expect("independent tag");
}
