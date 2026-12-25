use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use xidl_parser::hir;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "xidl-parser-versioned-include-{name}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn join(&self, path: impl AsRef<Path>) -> PathBuf {
        self.0.join(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unique_temp_dir(name: &str) -> TempDir {
    TempDir::new(name)
}

fn write_file(path: &Path, source: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, source).expect("write fixture");
}

fn parse_hir(path: &Path) -> xidl_parser::error::ParserResult<hir::Specification> {
    let source = fs::read_to_string(path).expect("read fixture");
    let typed = xidl_parser::parser::parser_text_with_resolver(
        &source,
        Some(path.to_str().unwrap()),
        &mut xidl_parser::parser::FsIncludeResolver,
    )?;
    xidl_parser::pipeline::Pipeline::lower_typed_ast(typed, Default::default(), path)
}

/// Module idents of `spec`, in declaration order.
fn module_idents(spec: &hir::Specification) -> Vec<String> {
    spec.0
        .iter()
        .filter_map(|definition| match definition {
            hir::Definition::ModuleDcl(module) => Some(module.ident.clone()),
            _ => None,
        })
        .collect()
}

/// Whether the module `ident` declares a member named `name`.
fn declares(spec: &hir::Specification, ident: &str, name: &str) -> bool {
    spec.0.iter().any(|definition| match definition {
        hir::Definition::ModuleDcl(module) if module.ident == ident => {
            module.definition.iter().any(|inner| {
                struct_names(std::slice::from_ref(inner))
                    .iter()
                    .any(|it| it == name)
            })
        }
        _ => false,
    })
}

const VERSIONED: &str = r#"
@version
enum ApiVersions {
    @rename("1.0") v1,
    @rename("2.0") v2,
};

struct Instant {
    string at;
    @added(ApiVersions::v2)
    @optional string monotonic;
};
"#;

#[test]
fn a_versioned_include_splices_only_that_version() {
    let dir = unique_temp_dir("splice");
    write_file(&dir.join("types.idl"), VERSIONED);
    let app = dir.join("app.idl");
    write_file(
        &app,
        "#include \"types.idl@v1\"\n\nstruct Event {\n    v1::Instant at;\n};\n",
    );

    let spec = parse_hir(&app).expect("versioned include parses");
    assert_eq!(module_idents(&spec), vec!["v1"]);
    assert!(declares(&spec, "v1", "Instant"));
    // The v2 member of `Instant` never reaches the including unit.
    let rendered = serde_json::to_string(&spec).expect("serialize");
    assert!(!rendered.contains("monotonic"), "{rendered}");
}

#[test]
fn a_version_a_file_does_not_declare_is_rejected() {
    let dir = unique_temp_dir("unknown-version");
    write_file(&dir.join("types.idl"), VERSIONED);
    let app = dir.join("app.idl");
    write_file(&app, "#include \"types.idl@v9\"\n");

    let err = parse_hir(&app).expect_err("unknown version is rejected");
    let message = err.to_string();
    assert!(message.contains("declares no version `v9`"), "{message}");
    assert!(message.contains("v1 (1.0)"), "{message}");
}

#[test]
fn a_version_on_an_unversioned_file_is_rejected() {
    let dir = unique_temp_dir("no-timeline");
    write_file(&dir.join("plain.idl"), "struct Plain { string value; };\n");
    let app = dir.join("app.idl");
    write_file(&app, "#include \"plain.idl@v1\"\n");

    let err = parse_hir(&app).expect_err("missing timeline is rejected");
    let message = err.to_string();
    assert!(
        message.contains("declares no version timeline"),
        "{message}"
    );
}

#[test]
fn a_plain_include_still_copies_the_whole_file() {
    let dir = unique_temp_dir("plain");
    write_file(&dir.join("types.idl"), VERSIONED);
    let app = dir.join("app.idl");
    write_file(
        &app,
        "#include \"types.idl\"\n\nstruct Event { string at; };\n",
    );

    let spec = parse_hir(&app).expect("plain include parses");
    assert_eq!(module_idents(&spec), Vec::<String>::new());
    assert!(struct_names(&spec.0).iter().any(|name| name == "Instant"));
}

#[test]
fn a_versioned_include_runs_hir_validation_and_propagates_integer_imports() {
    let dir = unique_temp_dir("validation-and-imports");
    let invalid_union = dir.join("bad_union.idl");
    write_file(
        &invalid_union,
        r#"
@version enum V { v1, v2 };
@http union Payload switch(long) { case 1: string value; };
"#,
    );
    let bad_app = dir.join("bad_app.idl");
    write_file(&bad_app, "#include \"bad_union.idl@v1\"\n");
    let err = parse_hir(&bad_app)
        .expect_err("invalid @http union in versioned include must be rejected")
        .to_string();
    assert!(err.contains("ContentType"), "{err}");

    let invalid_transport = dir.join("bad_transport.idl");
    write_file(
        &invalid_transport,
        r#"
@version(in="header", name="Host") enum V { v1, v2 };
struct Item { string id; };
"#,
    );
    let bad_transport_app = dir.join("bad_transport_app.idl");
    write_file(&bad_transport_app, "#include \"bad_transport.idl@v1\"\n");
    let err = parse_hir(&bad_transport_app)
        .expect_err("reserved version transport header in versioned include must be rejected")
        .to_string();
    assert!(err.contains("reserved for HTTP transport"), "{err}");

    let bounded = dir.join("bounded.idl");
    write_file(
        &bounded,
        r#"
@version enum V { v1, v2 };
struct Batch {
    sequence<string, limits::MAX_ITEMS> items;
};
"#,
    );
    let bounded_app = dir.join("bounded_app.idl");
    write_file(&bounded_app, "#include \"bounded.idl@v1\"\n");
    let source = fs::read_to_string(&bounded_app).expect("read bounded fixture");
    let typed = xidl_parser::parser::parser_text_with_resolver(
        &source,
        Some(bounded_app.to_str().unwrap()),
        &mut xidl_parser::parser::FsIncludeResolver,
    )
    .expect("parse bounded app");
    let limits_typed =
        xidl_parser::parser::parser_text("const long MAX_ITEMS = 8;").expect("parse limits");
    let limits_spec = xidl_parser::pipeline::Pipeline::lower_source_spec(
        limits_typed,
        Path::new("limits.idl"),
        &mut xidl_parser::parser::FsIncludeResolver,
    )
    .expect("lower limits");
    let mut exports = xidl_parser::semantic::IntegerExports::default();
    exports.record(&limits_spec, None);
    let mut imports = xidl_parser::semantic::IntegerImports::new(["limits".to_string()]);
    imports.bind("limits", &exports, std::iter::empty());

    let missing_imports_err = xidl_parser::pipeline::Pipeline::lower_typed_ast(
        typed.clone(),
        hir::ParserProperties::new(),
        &bounded_app,
    )
    .expect_err("versioned include without integer imports must fail")
    .to_string();
    assert!(
        missing_imports_err.contains("MAX_ITEMS"),
        "{missing_imports_err}"
    );

    let mut props = hir::ParserProperties::new();
    props.insert(
        xidl_parser::semantic::INTEGER_IMPORTS_PROPERTY.to_string(),
        serde_json::to_value(&imports).expect("serialize integer imports"),
    );
    let spec = xidl_parser::pipeline::Pipeline::lower_typed_ast(typed, props, &bounded_app)
        .expect("versioned include should propagate integer imports");
    assert!(declares(&spec, "v1", "Batch"));
}

/// Names of the structs `definitions` declare, modules included.
fn struct_names(definitions: &[hir::Definition]) -> Vec<String> {
    let mut names = Vec::new();
    for definition in definitions {
        match definition {
            hir::Definition::ModuleDcl(module) => {
                names.extend(struct_names(&module.definition));
            }
            hir::Definition::TypeDcl(hir::TypeDcl::ConstrTypeDcl(
                hir::ConstrTypeDcl::StructDcl(value),
            ))
            | hir::Definition::ConstrTypeDcl(hir::ConstrTypeDcl::StructDcl(value)) => {
                names.push(value.ident.clone());
            }
            _ => {}
        }
    }
    names
}
