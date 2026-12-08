use std::collections::HashMap;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

fn test_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn invalid_case_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("invalid")
        .join(name)
}

fn invalid_case_source(name: &str) -> (PathBuf, String) {
    let path = invalid_case_path(name);
    let source = fs::read_to_string(&path).expect("read invalid idl fixture");
    (path, source)
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".to_string()
    }
}

fn generate_error(lang: &str, fixture: &str) -> String {
    let _guard = test_lock().lock().expect("lock validation tests");
    let (_path, source) = invalid_case_source(fixture);
    match panic::catch_unwind(AssertUnwindSafe(|| {
        xidlc::generate_from_source(lang, &source, HashMap::new()).map_err(|err| err.to_string())
    })) {
        Ok(Ok(_)) => panic!("fixture should fail"),
        Ok(Err(err)) => err,
        Err(payload) => panic_message(payload),
    }
}

#[test]
fn rejects_invalid_stream_codecs_for_http_targets() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_stream_invalid_codec.idl");
        assert!(
            err.contains("unsupported @stream_codec value"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_invalid_server_stream_methods_for_http_targets() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_stream_invalid_server_method.idl");
        assert!(err.contains("@server_stream method"), "{lang}: {err}");
        assert!(err.contains("must use GET"), "{lang}: {err}");
    }
}

#[test]
fn accepts_typescript_bidi_stream_fixture() {
    // typescript-rest now generates typed WebSocket sessions for @bidi_stream.
    let _guard = test_lock().lock().expect("lock validation tests");
    let (_path, source) = invalid_case_source("http_stream_bidi_typescript.idl");
    let result = xidlc::generate_from_source("ts-rest", &source, HashMap::new());
    if let Err(err) = result {
        panic!("ts-rest should support @bidi_stream: {err}");
    }
}

#[test]
fn rejects_raw_upgrade_on_typescript_and_go() {
    for lang in ["ts-rest", "go-rest"] {
        let err = generate_error(lang, "http_upgrade_raw_unsupported.idl");
        assert!(
            err.contains("does not support raw @upgrade"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_non_body_client_stream_inputs_for_axum_and_typescript() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest"] {
        let err = generate_error(lang, "http_client_stream_path_param.idl");
        assert!(
            err.contains("body parameters only") || err.contains("@client_stream"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_duplicate_security_annotations() {
    for lang in ["rest-hir", "axum", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_security_duplicate_basic.idl");
        assert!(
            err.contains("duplicate @http_basic annotation"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_conflicting_no_security_annotations() {
    for lang in ["rest-hir", "axum", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_security_conflict_no_security.idl");
        assert!(
            err.contains("@no_security cannot be combined with other security annotations"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_unary_conflicting_param_sources() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_unary_conflicting_param_source.idl");
        assert!(
            err.contains("conflicting source annotations"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_missing_query_template_bindings() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_unary_query_template_missing_binding.idl");
        assert!(
            err.contains(
                "query template variable 'region' has no matching request-side query parameter"
            ),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_renamed_path_parameters_without_path_annotation() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_renamed_path_missing_path_annotation.idl");
        assert!(
            err.contains("uses @rename(\"message_id\") but is not annotated with @path"),
            "{lang}: {err}"
        );
        assert!(
            err.contains("@path @rename(\"message_id\") string id"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_duplicate_route_bindings_for_http_targets() {
    // The invariant lives in `rest_hir`, so every HTTP target rejects it,
    // including the ones that used to have no check of their own.
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_unary_duplicate_route_binding.idl");
        assert!(
            err.contains("duplicate HTTP route binding"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn rejects_additional_invalid_security_annotations() {
    for lang in ["rest-hir", "axum", "go-rest", "openapi"] {
        let duplicate_bearer = generate_error(lang, "http_security_duplicate_bearer.idl");
        assert!(
            duplicate_bearer.contains("duplicate @http_bearer annotation"),
            "{lang}: {duplicate_bearer}"
        );

        let missing_name = generate_error(lang, "http_security_api_key_missing_name.idl");
        assert!(
            missing_name.contains("@api_key requires non-empty name=..."),
            "{lang}: {missing_name}"
        );

        let invalid_location = generate_error(lang, "http_security_api_key_invalid_location.idl");
        assert!(
            invalid_location.contains("must be one of header|query|cookie"),
            "{lang}: {invalid_location}"
        );
    }
}

#[test]
fn rejects_additional_invalid_stream_shapes() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_stream_mutually_exclusive.idl");
        assert!(err.contains("mutually exclusive"), "{lang}: {err}");
    }

    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_stream_client_sse.idl");
        assert!(
            err.contains("supports only NDJSON for @client_stream methods")
                || err.contains("@stream_codec(\"sse\") requires @server_stream"),
            "{lang}: {err}"
        );
    }
}

#[test]
fn http_union_rules_are_shared_by_source_generation_targets() {
    let _guard = test_lock().lock().expect("lock validation tests");
    for lang in [
        "hir",
        "rust",
        "typescript",
        "rest-hir",
        "rust-axum",
        "typescript-rest",
        "go-rest",
        "openapi",
    ] {
        for (source, expected) in [
            (
                "@http union Payload switch(ContentType) { case ContentType::Json: string value; }; struct Meta { ContentType media; };",
                "ordinary IDL values cannot reference runtime types",
            ),
            (
                "enum Mime { Json, }; @http union Payload switch(Mime) { case Mime::Json: string value; };",
                "must resolve to the built-in ::ContentType",
            ),
            (
                "@http union Payload switch(ContentType) { default: string value; };",
                "no default",
            ),
            (
                "@http union Payload switch(ContentType) { case ContentType::Json: string a; case ContentType::Json: string b; };",
                "duplicate ContentType case",
            ),
            (
                "enum Other { Json, }; @http union Payload switch(ContentType) { case Other::Json: string value; };",
                "must name a member",
            ),
        ] {
            let error = xidlc::generate_from_source(lang, source, HashMap::new())
                .err()
                .expect("source generation must reject an invalid HTTP union");
            assert!(error.to_string().contains(expected), "{lang}: {error}");
        }
    }
}

#[test]
fn rejects_route_segment_parameter_affixes_for_http_targets() {
    for lang in ["rest-hir", "axum", "ts-rest", "go-rest", "openapi"] {
        let err = generate_error(lang, "http_route_segment_affix.idl");
        assert!(
            err.contains("must occupy a full path segment"),
            "{lang}: {err}"
        );
    }
}
