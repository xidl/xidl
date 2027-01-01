use super::{Error, ErrorCode};

#[test]
fn error_code_values_and_display_match_jsonrpc_constants() {
    let pairs = [
        (ErrorCode::ParseError, -32700),
        (ErrorCode::InvalidRequest, -32600),
        (ErrorCode::MethodNotFound, -32601),
        (ErrorCode::InvalidParams, -32602),
        (ErrorCode::InternalError, -32603),
        (ErrorCode::ServerError, -32000),
    ];

    for (code, value) in pairs {
        assert_eq!(code.code(), value);
        assert_eq!(code.to_string(), value.to_string());
        assert_eq!(ErrorCode::from(value), code);
    }
    assert_eq!(ErrorCode::from(-32001), ErrorCode::Custom(-32001));
    assert_ne!(ErrorCode::MethodNotFound, ErrorCode::InvalidParams);
}

#[test]
fn helper_constructors_build_expected_rpc_errors() {
    let missing = Error::method_not_found("ping");
    assert!(missing.is_method_not_found());
    assert!(matches!(
        missing,
        Error::Rpc {
            code: ErrorCode::MethodNotFound,
            ref message,
            data: None,
        } if message == "method not found: ping"
    ));

    let invalid = Error::invalid_params("bad payload");
    assert!(!invalid.is_method_not_found());
    assert!(matches!(
        invalid,
        Error::Rpc {
            code: ErrorCode::InvalidParams,
            ref message,
            data: None,
        } if message == "bad payload"
    ));

    let internal = Error::internal_error("boom");
    assert_eq!(internal.rpc_code(), Some(ErrorCode::InternalError));
    assert!(matches!(
        internal,
        Error::Rpc {
            code: ErrorCode::InternalError,
            ref message,
            data: None,
        } if message == "boom"
    ));

    let custom = Error::custom(
        -32042,
        "rate limited",
        Some(serde_json::json!({"retry": 3})),
    );
    assert_eq!(custom.rpc_code(), Some(ErrorCode::Custom(-32042)));
    assert!(matches!(
        custom,
        Error::Rpc {
            code: ErrorCode::Custom(-32042),
            ref message,
            data: Some(ref data),
        } if message == "rate limited" && data == &serde_json::json!({"retry": 3})
    ));

    let mapped_standard = Error::custom(-32601, "missing", None);
    assert_eq!(mapped_standard.rpc_code(), Some(ErrorCode::MethodNotFound));
    assert!(mapped_standard.is_method_not_found());

    assert_eq!(Error::Protocol("oops").rpc_code(), None);
    assert!(!Error::Protocol("oops").is_method_not_found());

    assert!(Error::RequestTimeout.is_timeout());
    assert!(
        Error::Io(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "write timed out",
        ))
        .is_timeout()
    );
    assert!(
        !Error::Io(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "broken",
        ))
        .is_timeout()
    );
    assert!(!internal.is_timeout());
    assert!(!Error::Protocol("oops").is_timeout());
}

#[test]
fn error_code_from_i64_preserves_reserved_codes_and_maps_rest_to_custom() {
    assert!(matches!(ErrorCode::from(-32700), ErrorCode::ParseError));
    assert!(matches!(ErrorCode::from(-32600), ErrorCode::InvalidRequest));
    assert!(matches!(ErrorCode::from(-32601), ErrorCode::MethodNotFound));
    assert!(matches!(ErrorCode::from(-32602), ErrorCode::InvalidParams));
    assert!(matches!(ErrorCode::from(-32603), ErrorCode::InternalError));
    assert!(matches!(ErrorCode::from(-32000), ErrorCode::ServerError));

    let custom = ErrorCode::from(-32001);
    assert!(matches!(custom, ErrorCode::Custom(code) if code == -32001));
    assert_eq!(custom.code(), -32001);
    assert_eq!(custom.to_string(), "-32001");
}

#[test]
fn msgpack_error_variant_is_available_without_msgpack_feature() {
    let err = Error::Msgpack("invalid msgpack frame".to_string());
    assert_eq!(err.to_string(), "msgpack error: invalid msgpack frame");
    assert!(!err.is_method_not_found());
    assert!(std::error::Error::source(&err).is_none());
}

#[cfg(feature = "msgpack")]
#[test]
fn rmp_serde_errors_convert_into_msgpack_variant() {
    let decode_err = rmp_serde::from_slice::<serde_json::Value>(&[0xc1])
        .expect_err("reserved msgpack marker must fail decode");
    let converted = Error::from(decode_err);
    assert!(matches!(converted, Error::Msgpack(_)));
    assert!(converted.to_string().starts_with("msgpack error: "));

    let mut short = [0_u8; 1];
    let mut cursor = std::io::Cursor::new(&mut short[..]);
    let encode_err = rmp_serde::encode::write(&mut cursor, &"longer-than-one-byte")
        .expect_err("short buffer must fail encode");
    let converted = Error::from(encode_err);
    assert!(matches!(converted, Error::Msgpack(_)));
    assert!(converted.to_string().starts_with("msgpack error: "));
}

#[cfg(feature = "tokio")]
#[test]
fn clone_for_broadcast_preserves_every_error_variant() {
    let io_clone = Error::Io(std::io::Error::new(
        std::io::ErrorKind::BrokenPipe,
        "pipe broke",
    ))
    .clone_for_broadcast();
    assert!(matches!(
        io_clone,
        Error::Io(err) if err.kind() == std::io::ErrorKind::BrokenPipe && err.to_string().contains("pipe broke")
    ));

    let json_err: serde_json::Error = serde::de::Error::custom("bad json");
    let json_clone = Error::Json(json_err).clone_for_broadcast();
    assert!(matches!(json_clone, Error::Json(err) if err.to_string().contains("bad json")));

    let msgpack_clone = Error::Msgpack("bad pack".to_string()).clone_for_broadcast();
    assert!(matches!(msgpack_clone, Error::Msgpack(msg) if msg == "bad pack"));

    let frame_clone = Error::FrameTooLarge {
        max: 1024,
        framing: "json",
    }
    .clone_for_broadcast();
    assert!(matches!(
        frame_clone,
        Error::FrameTooLarge {
            max: 1024,
            framing: "json"
        }
    ));

    let rpc_clone = Error::Rpc {
        code: ErrorCode::InvalidParams,
        message: "bad".to_string(),
        data: Some(serde_json::json!({"field": "x"})),
    }
    .clone_for_broadcast();
    assert!(matches!(
        rpc_clone,
        Error::Rpc {
            code: ErrorCode::InvalidParams,
            message,
            data,
        } if message == "bad" && data == Some(serde_json::json!({"field": "x"}))
    ));

    assert!(matches!(
        Error::RequestTimeout.clone_for_broadcast(),
        Error::RequestTimeout
    ));
    assert!(matches!(
        Error::Protocol("proto").clone_for_broadcast(),
        Error::Protocol("proto")
    ));
}
