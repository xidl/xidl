use super::super::semantics::effective_deprecated;
use super::*;
use crate::hir::{Annotation, AnnotationParams, ParamAttribute, TypeSpec};

fn builtin(name: &str, raw: &str) -> Annotation {
    Annotation::Builtin {
        name: name.to_string(),
        params: Some(AnnotationParams::Raw(raw.to_string())),
    }
}

fn param(name: &str, kind: HttpParamKind) -> HttpParam {
    HttpParam {
        name: name.to_string(),
        wire_name: name.to_string(),
        ty: TypeSpec::Boolean,
        kind,
        optional: false,
        flatten: false,
    }
}

#[test]
fn helpers_cover_default_sources_and_names() {
    assert_eq!(default_param_source(HttpMethod::Get), HttpParamKind::Query);
    assert_eq!(default_param_source(HttpMethod::Post), HttpParamKind::Body);
    assert_eq!(
        ParamAttribute::direction(Some(&ParamAttribute("out".to_string()))),
        HttpParamDirection::Out
    );
    assert_eq!(
        ParamAttribute::direction(Some(&ParamAttribute("inout".to_string()))),
        HttpParamDirection::InOut
    );
    assert_eq!(ParamAttribute::direction(None), HttpParamDirection::In);
    assert_eq!(HttpMethod::Patch.as_str(), "PATCH");
}

#[test]
fn deprecated_and_basic_auth_resolution_prefers_item_annotations() {
    let interface = vec![
        builtin("deprecated", r#"since="2026-01-01""#),
        builtin("http_basic", r#"realm="api""#),
    ];
    let item = vec![
        builtin("deprecated", r#"since="2026-02-01""#),
        builtin("http_basic", r#"realm="item""#),
    ];
    assert_eq!(
        effective_basic_auth_realm(&interface, &item).as_deref(),
        Some("item")
    );
    assert_eq!(
        effective_deprecated(&[&item, &interface])
            .unwrap()
            .and_then(|info| info.since)
            .as_deref(),
        Some("2026-02-01T00:00:00Z")
    );
    assert_eq!(
        effective_deprecated(&[&[], &interface])
            .unwrap()
            .and_then(|info| info.since)
            .as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
}

#[test]
fn validates_header_cookie_stream_and_path_constraints() {
    assert!(
        validate_header_name("", "trace")
            .expect_err("empty header")
            .contains("empty @header")
    );
    assert!(validate_header_name("X-Trace-Id", "trace").is_ok());
    assert!(
        validate_header_name(":method", "trace")
            .expect_err("pseudo header")
            .contains("reserved pseudo-header")
    );
    assert!(
        validate_cookie_name("", "cookie")
            .expect_err("empty cookie")
            .contains("empty @cookie")
    );
    assert!(validate_cookie_name("session", "cookie").is_ok());
    assert!(
        validate_cookie_name("bad cookie", "cookie")
            .expect_err("cookie name")
            .contains("invalid @cookie")
    );

    let stream_err = validate_stream_shape(
        "upload",
        super::super::semantics::HttpStreamConfig {
            kind: Some(HttpStreamKind::Client),
            codec: HttpStreamCodec::Sse,
        },
    )
    .expect_err("stream shape");
    assert!(stream_err.contains("requires @server_stream"));

    let method_err =
        validate_stream_method("watch", Some(HttpStreamKind::Server), HttpMethod::Post)
            .expect_err("stream method");
    assert!(method_err.contains("must use GET"));

    let mut optional_path = param("id", HttpParamKind::Path);
    optional_path.optional = true;
    assert!(
        validate_projected_param(
            "get_city",
            &optional_path,
            HttpParamDirection::In,
            &[std::collections::HashSet::from(["id".to_string()])],
        )
        .expect_err("optional path")
        .contains("@optional")
    );

    let flatten_out = HttpParam {
        flatten: true,
        ..param("body", HttpParamKind::Body)
    };
    assert!(
        validate_projected_param("set", &flatten_out, HttpParamDirection::Out, &[])
            .expect_err("flatten out")
            .contains("@flatten")
    );
    assert!(
        validate_projected_param(
            "get_city",
            &param("id", HttpParamKind::Path),
            HttpParamDirection::In,
            &[
                std::collections::HashSet::from(["id".to_string()]),
                std::collections::HashSet::new(),
            ],
        )
        .expect_err("path in some routes")
        .contains("not present in every route template")
    );
    assert!(
        validate_projected_param(
            "get_city",
            &param("id", HttpParamKind::Header),
            HttpParamDirection::In,
            &[]
        )
        .is_ok()
    );
}

#[test]
fn validates_route_bindings_request_shape_and_head_constraints() {
    let routes = vec![HttpRoute {
        path: "/cities/{id}".to_string(),
        path_params: vec!["id".to_string()],
        query_params: vec!["region".to_string()],
    }];
    let path_counts = std::collections::HashMap::from([("id".to_string(), 1_usize)]);
    let query_counts = std::collections::HashMap::from([("region".to_string(), 1_usize)]);
    let request_params = vec![param("id", HttpParamKind::Path)];
    validate_route_bindings(
        "get_city",
        &routes,
        &RouteBindingIndex {
            request_params: &request_params,
            path: &path_counts,
            query: &query_counts,
        },
    )
    .unwrap();

    let err = validate_route_bindings(
        "get_city",
        &routes,
        &RouteBindingIndex {
            request_params: &request_params,
            path: &std::collections::HashMap::new(),
            query: &query_counts,
        },
    )
    .expect_err("missing path binding");
    assert!(err.contains("has no matching request-side path parameter"));
    let err = validate_route_bindings(
        "get_city",
        &routes,
        &RouteBindingIndex {
            request_params: &request_params,
            path: &std::collections::HashMap::from([("id".to_string(), 2_usize)]),
            query: &query_counts,
        },
    )
    .expect_err("duplicate path binding");
    assert!(err.contains("is bound by multiple"));

    let mut renamed = param("message_id", HttpParamKind::Query);
    renamed.name = "id".to_string();
    let err = validate_route_bindings(
        "read",
        &[HttpRoute {
            path: "/messages/{message_id}".to_string(),
            path_params: vec!["message_id".to_string()],
            query_params: Vec::new(),
        }],
        &RouteBindingIndex {
            request_params: &[renamed],
            path: &std::collections::HashMap::new(),
            query: &std::collections::HashMap::new(),
        },
    )
    .expect_err("missing @path annotation");
    assert!(err.contains("uses @rename(\"message_id\") but is not annotated with @path"));
    assert!(err.contains("@path @rename(\"message_id\") string id"));

    let request_params = vec![
        param("a", HttpParamKind::Body),
        param("b", HttpParamKind::Header),
    ];
    let err = validate_request_shape(
        "upload",
        Some(HttpStreamKind::Client),
        &request_params,
        false,
    )
    .expect_err("non-body request");
    assert!(err.contains("body parameters only"));
    let err = validate_request_shape("chat", Some(HttpStreamKind::Bidi), &request_params, false)
        .expect_err("bidi non-body request");
    assert!(err.contains("@bidi_stream"));

    let flattened = vec![
        HttpParam {
            flatten: true,
            ..param("a", HttpParamKind::Body)
        },
        param("b", HttpParamKind::Body),
    ];
    let err =
        validate_request_shape("upload", None, &flattened, false).expect_err("flattened body");
    assert!(err.contains("requires exactly one request-side body parameter"));

    let head_err = validate_head_constraints(
        "head_city",
        HttpMethod::Head,
        &[param("etag", HttpParamKind::Header)],
        Some(&TypeSpec::Boolean),
    )
    .expect_err("head response");
    assert!(head_err.contains("must return void"));
    validate_head_constraints("head_city", HttpMethod::Head, &[], None).unwrap();
    validate_head_constraints(
        "head_city",
        HttpMethod::Head,
        &[
            param("etag", HttpParamKind::Header),
            param("session", HttpParamKind::Cookie),
        ],
        None,
    )
    .unwrap();
    let body_error = validate_head_constraints(
        "head_city",
        HttpMethod::Head,
        &[param("value", HttpParamKind::Body)],
        None,
    )
    .unwrap_err();
    assert!(body_error.contains("must return void"));

    assert_eq!(HttpMethod::Post.as_str(), "POST");
    assert_eq!(HttpMethod::Put.as_str(), "PUT");
    assert_eq!(HttpMethod::Delete.as_str(), "DELETE");
    assert_eq!(HttpMethod::Head.as_str(), "HEAD");
    assert_eq!(HttpMethod::Options.as_str(), "OPTIONS");
}

#[test]
fn test_validate_upgrade_constraints() {
    use super::super::semantics::UpgradeMode;

    assert!(
        UpgradeValidationInput {
            op_name: "op",
            upgrade_mode: None,
            method: HttpMethod::Get,
            request_params: &[],
            return_type: None,
        }
        .validate()
        .is_ok()
    );

    let err = UpgradeValidationInput {
        op_name: "op",
        upgrade_mode: Some(UpgradeMode::Raw),
        method: HttpMethod::Get,
        request_params: &[],
        return_type: Some(&TypeSpec::Boolean),
    }
    .validate()
    .unwrap_err();
    assert!(err.contains("must return void"), "{err}");

    let err = UpgradeValidationInput {
        op_name: "op",
        upgrade_mode: Some(UpgradeMode::Raw),
        method: HttpMethod::Post,
        request_params: &[],
        return_type: None,
    }
    .validate()
    .unwrap_err();
    assert!(err.contains("must use GET"), "{err}");

    let err = UpgradeValidationInput {
        op_name: "op",
        upgrade_mode: Some(UpgradeMode::Raw),
        method: HttpMethod::Get,
        request_params: &[HttpParam {
            name: "body".into(),
            wire_name: "body".into(),
            ty: TypeSpec::Boolean,
            kind: HttpParamKind::Body,
            optional: false,
            flatten: false,
        }],
        return_type: None,
    }
    .validate()
    .unwrap_err();
    assert!(err.contains("cannot have @body"), "{err}");

    assert!(
        UpgradeValidationInput {
            op_name: "op",
            upgrade_mode: Some(UpgradeMode::WebSocket),
            method: HttpMethod::Get,
            request_params: &[],
            return_type: None,
        }
        .validate()
        .is_ok()
    );
}

#[test]
fn test_validate_websocket_stream_items() {
    let err = validate_websocket_stream_items("op", &[], &[]).unwrap_err();
    assert!(err.contains("at least one in or out"), "{err}");

    let item = HttpParam {
        name: "msg".into(),
        wire_name: "msg".into(),
        ty: TypeSpec::Boolean,
        kind: HttpParamKind::Body,
        optional: false,
        flatten: false,
    };
    assert!(validate_websocket_stream_items("op", &[item], &[]).is_ok());
}
