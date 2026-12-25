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
    }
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

    assert!(!Error::Protocol("oops").is_method_not_found());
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
