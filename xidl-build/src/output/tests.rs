//! Unit tests for staged single-file output discovery and publication.

use super::{OutputDocument, StagedOutput};
use crate::error::Error;
use std::fs;
use std::path::PathBuf;

#[test]
fn rejects_unsupported_languages_for_output_filename() {
    let err = OutputDocument::for_inputs("rust", &[PathBuf::from("api.idl")])
        .err()
        .expect("rust must not support with_output_filename");
    assert!(
        matches!(err, Error::Config(ref message) if message.contains("openapi/openrpc/mcp")),
        "unexpected error: {err:?}"
    );
}

#[test]
fn resolves_mcp_exact_and_versioned_documents() {
    let root = tempfile::tempdir().expect("create temp root");
    let library = root.path().join("mcp_lib");
    fs::create_dir_all(&library).expect("create library dir");
    let staging = tempfile::tempdir().expect("create staging dir");
    fs::write(staging.path().join("openapi_city.json"), "{}").expect("write decoy prefix");

    let exact = staging.path().join("mcp_city.json");
    let v1 = staging.path().join("mcp_city.v1.json");
    fs::write(&exact, "{}").expect("write exact mcp document");
    fs::write(&v1, "{}").expect("write v1 mcp document");

    let doc = OutputDocument::for_inputs("mcp", &[PathBuf::from("api/city.idl")])
        .expect("plain mcp selector");
    assert_eq!(doc.resolve(staging.path()).expect("resolve exact"), exact);
    fs::remove_file(&exact).expect("remove exact");
    assert_eq!(doc.resolve(staging.path()).expect("resolve v1"), v1);

    let lib_selector =
        OutputDocument::for_inputs("mcp", std::slice::from_ref(&library)).expect("mcp library");
    assert_eq!(
        lib_selector
            .resolve(staging.path())
            .expect("resolve library v1"),
        v1
    );

    let v2 = staging.path().join("mcp_city.v2.json");
    fs::write(&v2, "{}").expect("write v2 mcp document");
    let multi = doc
        .resolve(staging.path())
        .expect_err("multiple mcp versions must fail");
    assert!(
        matches!(
            multi,
            Error::Compile(ref message)
                if message.contains("one document per API version")
                    && message.contains("mcp_city.v1.json, mcp_city.v2.json")
        ),
        "unexpected error: {multi:?}"
    );

    fs::remove_file(&v1).expect("remove v1");
    fs::remove_file(&v2).expect("remove v2");
    let missing = doc
        .resolve(staging.path())
        .expect_err("missing mcp document must fail");
    assert!(
        matches!(missing, Error::Compile(ref message) if message.contains("mcp_city.json")),
        "unexpected error: {missing:?}"
    );
    let lib_missing = lib_selector
        .resolve(staging.path())
        .expect_err("empty mcp library staging must fail");
    assert!(
        matches!(lib_missing, Error::Compile(ref message) if message.contains("mcp_*.json")),
        "unexpected error: {lib_missing:?}"
    );
}

#[test]
fn resolves_plain_exact_and_versioned_documents() {
    let staging = tempfile::tempdir().expect("create staging dir");
    fs::create_dir_all(staging.path().join("openapi_city.v9.json")).expect("create decoy dir");
    fs::write(staging.path().join("openapi_city_extra.json"), "{}").expect("write decoy prefix");
    fs::write(staging.path().join("openapi_city.v1.txt"), "{}").expect("write decoy ext");
    fs::write(staging.path().join("openapi_other.v1.json"), "{}").expect("write decoy unit");

    let exact = staging.path().join("openapi_city.json");
    let v1 = staging.path().join("openapi_city.v1.json");
    fs::write(&exact, "{}").expect("write exact document");
    fs::write(&v1, "{}").expect("write v1 document");

    let doc = OutputDocument::for_inputs("openapi", &[PathBuf::from("api/city.idl")])
        .expect("plain openapi selector");
    assert_eq!(
        doc.resolve(staging.path())
            .expect("prefer exact over versioned"),
        exact
    );

    fs::remove_file(&exact).expect("remove exact");
    assert_eq!(
        doc.resolve(staging.path()).expect("resolve single version"),
        v1
    );

    let v2 = staging.path().join("openapi_city.v2.json");
    fs::write(&v2, "{}").expect("write v2 document");
    let err = doc
        .resolve(staging.path())
        .expect_err("multiple versions must fail");
    assert!(
        matches!(
            err,
            Error::Compile(ref message)
                if message.contains("one document per API version")
                    && message.contains("openapi_city.v1.json, openapi_city.v2.json")
        ),
        "unexpected error: {err:?}"
    );

    fs::remove_file(&v1).expect("remove v1");
    fs::remove_file(&v2).expect("remove v2");
    let missing = doc
        .resolve(staging.path())
        .expect_err("missing output must fail");
    assert!(
        matches!(missing, Error::Compile(ref message) if message.contains("openapi_city.json")),
        "unexpected error: {missing:?}"
    );
}

#[test]
fn resolves_library_directory_and_manifest_documents() {
    let root = tempfile::tempdir().expect("create temp root");
    let library = root.path().join("greeter_lib");
    fs::create_dir_all(&library).expect("create library dir");
    let manifest = library.join("xidl.toml");
    fs::write(&manifest, "name = \"greeter\"\nversion = \"1.0.0\"\n").expect("write manifest");

    let staging = tempfile::tempdir().expect("create staging dir");
    fs::create_dir_all(staging.path().join("openapi_dir.json")).expect("create decoy dir");
    fs::write(staging.path().join("openrpc_ignored.json"), "{}").expect("write decoy prefix");
    fs::write(staging.path().join("openapi_notes.txt"), "{}").expect("write decoy ext");
    let generated = staging.path().join("openapi_hello_world.json");
    fs::write(&generated, "{}").expect("write generated openapi");

    let from_dir = OutputDocument::for_inputs("openapi", std::slice::from_ref(&library))
        .expect("library dir selector");
    assert_eq!(
        from_dir
            .resolve(staging.path())
            .expect("resolve library dir"),
        generated
    );

    let from_manifest = OutputDocument::for_inputs("openapi", std::slice::from_ref(&manifest))
        .expect("manifest file selector");
    assert_eq!(
        from_manifest
            .resolve(staging.path())
            .expect("resolve manifest file"),
        generated
    );

    // Multiple distinct unit outputs inside one library cannot be collapsed to one filename.
    fs::write(staging.path().join("openapi_other.json"), "{}").expect("write second document");
    let ambiguous = from_dir
        .resolve(staging.path())
        .expect_err("multiple distinct library documents must fail");
    assert!(
        matches!(
            ambiguous,
            Error::Compile(ref message)
                if message.contains("multiple documents")
                    && message.contains("openapi_hello_world.json, openapi_other.json")
        ),
        "unexpected error: {ambiguous:?}"
    );
}

#[test]
fn library_directory_detects_multi_version_distinct_units_and_missing_outputs() {
    let root = tempfile::tempdir().expect("create temp root");
    let library = root.path().join("versioned_lib");
    fs::create_dir_all(&library).expect("create library dir");
    let staging = tempfile::tempdir().expect("create staging dir");

    let selector = OutputDocument::for_inputs("openrpc", std::slice::from_ref(&library))
        .expect("openrpc library");
    let empty = selector
        .resolve(staging.path())
        .expect_err("empty staging must fail");
    assert!(
        matches!(empty, Error::Compile(ref message) if message.contains("openrpc_*.json")),
        "unexpected error: {empty:?}"
    );

    fs::write(staging.path().join("openrpc_service.v2.json"), "{}").expect("write v2");
    fs::write(staging.path().join("openrpc_service.v1.json"), "{}").expect("write v1");
    let multi_version = selector
        .resolve(staging.path())
        .expect_err("multiple versions of one library unit must fail");
    assert!(
        matches!(
            multi_version,
            Error::Compile(ref message)
                if message.contains("one document per API version")
                    && message.contains("openrpc_service.v1.json, openrpc_service.v2.json")
        ),
        "unexpected error: {multi_version:?}"
    );

    let openapi_selector =
        OutputDocument::for_inputs("openapi", &[library]).expect("openapi library");

    // Versioned files from distinct units report "multiple documents", not a version conflict.
    let distinct = tempfile::tempdir().expect("create distinct staging");
    fs::write(distinct.path().join("openapi_b.v1.json"), "{}").expect("write b");
    fs::write(distinct.path().join("openapi_a.v1.json"), "{}").expect("write a");
    fs::write(distinct.path().join("openrpc_ignored.json"), "{}").expect("write decoy");
    let err = openapi_selector
        .resolve(distinct.path())
        .expect_err("distinct versioned units must fail");
    assert!(
        matches!(
            err,
            Error::Compile(ref message)
                if message.contains("multiple documents")
                    && message.contains("openapi_a.v1.json, openapi_b.v1.json")
        ),
        "unexpected error: {err:?}"
    );

    // Dotted unit stems are grouped as one versioned unit.
    let dotted = tempfile::tempdir().expect("create dotted staging");
    fs::write(dotted.path().join("openapi_my.svc.v2.json"), "{}").expect("write v2");
    fs::write(dotted.path().join("openapi_my.svc.v1.json"), "{}").expect("write v1");
    let err = openapi_selector
        .resolve(dotted.path())
        .expect_err("dotted multi-version unit must fail");
    assert!(
        matches!(
            err,
            Error::Compile(ref message)
                if message.contains("one document per API version")
                    && message.contains("openapi_my.svc.v1.json, openapi_my.svc.v2.json")
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn staged_output_publishes_supporting_files_and_replaces_destination() {
    let root = tempfile::tempdir().expect("create temp root");
    let out_dir = root.path().join("nested/out");
    let dest = out_dir.join("api.json");
    fs::create_dir_all(&out_dir).expect("create out dir");
    fs::write(&dest, "stale").expect("write previous destination");

    let staged = StagedOutput::new(dest.clone()).expect("create staging dir");
    let stage_dir = staged.directory().to_path_buf();
    let source = stage_dir.join("openapi_city.json");
    let nested_dir = stage_dir.join("schemas");
    fs::create_dir_all(&nested_dir).expect("create nested supporting dir");
    fs::write(&source, "{\"openapi\":\"3.1.0\"}").expect("write primary doc");
    fs::write(nested_dir.join("common.json"), "{}").expect("write supporting doc");

    staged.publish(&source).expect("publish staged output");

    assert_eq!(
        fs::read_to_string(&dest).expect("read destination"),
        "{\"openapi\":\"3.1.0\"}"
    );
    assert_eq!(
        fs::read_to_string(out_dir.join("schemas/common.json")).expect("read supporting doc"),
        "{}"
    );
    assert!(!out_dir.join("openapi_city.json").exists());
    assert!(!stage_dir.exists(), "staging directory must be cleaned up");
}

#[test]
fn staged_output_rejects_companion_conflict_without_clobbering_destination() {
    let root = tempfile::tempdir().expect("create temp root");
    let dest = root.path().join("shared.json");
    fs::write(&dest, "previous").expect("write existing destination");

    let staged = StagedOutput::new(dest.clone()).expect("create staging dir");
    let stage_dir = staged.directory().to_path_buf();
    let source = stage_dir.join("openapi_city.json");
    fs::write(&source, "new-entry").expect("write primary doc");
    fs::write(stage_dir.join("shared.json"), "companion").expect("write colliding companion");

    let err = staged
        .publish(&source)
        .expect_err("companion colliding with destination name must fail");
    assert!(
        matches!(
            err,
            Error::Config(ref message)
                if message.contains("conflicts with a generated supporting document")
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        fs::read_to_string(&dest).expect("read destination"),
        "previous"
    );
    assert!(
        !stage_dir.exists(),
        "staging directory must be cleaned up on error"
    );
}
