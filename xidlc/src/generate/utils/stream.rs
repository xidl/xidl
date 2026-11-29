use crate::error::{IdlcError, IdlcResult};
use xidl_parser::rest_hir::{
    HttpOperation,
    semantics::{
        HttpStreamCodec, HttpStreamKind, HttpStreamTargetSupport, UpgradeMode, WebSocketCodec,
        validate_http_stream_target,
    },
};

/// Transport capabilities a REST target exposes for stream operations.
pub(crate) struct RestStreamSupport<'a> {
    /// Target name used in validation errors.
    pub(crate) target: &'a str,
    /// Whether the target renders bidirectional streams.
    pub(crate) supports_bidi: bool,
    /// Whether bidirectional streams require the JSON WebSocket codec.
    pub(crate) requires_json_websocket: bool,
    /// Whether the target renders raw `@upgrade` operations.
    pub(crate) supports_raw_upgrade: bool,
}

/// Validates that a REST target can render an operation's stream transport.
pub(crate) fn validate_rest_stream_target(
    op: &HttpOperation,
    support: RestStreamSupport<'_>,
) -> IdlcResult<()> {
    let target_support = HttpStreamTargetSupport {
        target: support.target,
        supports_bidi: support.supports_bidi,
        server_codec: HttpStreamCodec::Sse,
        client_codec: HttpStreamCodec::Ndjson,
        server_method: "GET",
        client_method: "POST",
        bidi_method: "GET",
    };
    validate_http_stream_target(&op.meta.name, op.meta.stream, target_support)
        .map_err(IdlcError::rpc)?;
    if support.requires_json_websocket
        && matches!(op.meta.stream.kind, Some(HttpStreamKind::Bidi))
        && matches!(op.meta.websocket.as_ref().map(|config| config.codec), Some(codec) if codec != WebSocketCodec::Json)
    {
        return Err(IdlcError::rpc(format!(
            "{} currently supports only codec = \"json\" for WebSocket methods: '{}'",
            support.target, op.meta.name
        )));
    }
    if !support.supports_raw_upgrade && matches!(op.meta.upgrade_mode, Some(UpgradeMode::Raw)) {
        return Err(IdlcError::rpc(format!(
            "{} currently does not support raw @upgrade methods: '{}'",
            support.target, op.meta.name
        )));
    }
    Ok(())
}
