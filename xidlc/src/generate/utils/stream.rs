use crate::error::{IdlcError, IdlcResult};
use xidl_parser::rest_hir::{
    HttpOperation,
    semantics::{HttpStreamCodec, HttpStreamConfig, HttpStreamKind, UpgradeMode, WebSocketCodec},
};

/// Stream codec and HTTP verb requirements supported by one REST generator target.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HttpStreamTargetSupport<'a> {
    /// Target name used in validation errors.
    pub(crate) target: &'a str,
    /// Whether the target supports `@bidi_stream`.
    pub(crate) supports_bidi: bool,
    /// Required wire codec for `@server_stream`.
    pub(crate) server_codec: HttpStreamCodec,
    /// Required wire codec for `@client_stream`.
    pub(crate) client_codec: HttpStreamCodec,
    /// Required HTTP method for `@server_stream`.
    pub(crate) server_method: &'a str,
    /// Required HTTP method for `@client_stream`.
    pub(crate) client_method: &'a str,
    /// Required HTTP method for `@bidi_stream`.
    pub(crate) bidi_method: &'a str,
}

/// Validates an operation's stream direction and codec against `support`.
pub(crate) fn validate_http_stream_target(
    op_name: &str,
    config: HttpStreamConfig,
    support: HttpStreamTargetSupport<'_>,
) -> Result<(), String> {
    match config.kind {
        Some(HttpStreamKind::Server) if config.codec != support.server_codec => Err(format!(
            "{} currently supports only {} for @server_stream methods: '{}'",
            support.target,
            stream_codec_name(support.server_codec),
            op_name
        )),
        Some(HttpStreamKind::Client) if config.codec != support.client_codec => Err(format!(
            "{} currently supports only {} for @client_stream methods: '{}'",
            support.target,
            stream_codec_name(support.client_codec),
            op_name
        )),
        Some(HttpStreamKind::Bidi) if !support.supports_bidi => Err(format!(
            "{} currently does not support @bidi_stream methods: '{}'",
            support.target, op_name
        )),
        Some(HttpStreamKind::Client | HttpStreamKind::Bidi)
            if config.codec == HttpStreamCodec::Sse =>
        {
            Err(format!(
                "@stream_codec(\"sse\") requires @server_stream on method '{}'",
                op_name
            ))
        }
        _ => Ok(()),
    }
}

/// Validates an operation's HTTP method against `support` for its stream direction.
pub(crate) fn validate_http_stream_method(
    op_name: &str,
    kind: Option<HttpStreamKind>,
    method: &str,
    support: HttpStreamTargetSupport<'_>,
) -> Result<(), String> {
    let method = method.to_ascii_uppercase();
    match kind {
        Some(HttpStreamKind::Server) if method != support.server_method => Err(format!(
            "@server_stream method '{}' must use {}",
            op_name, support.server_method
        )),
        Some(HttpStreamKind::Client) if method != support.client_method => Err(format!(
            "@client_stream method '{}' must use {}",
            op_name, support.client_method
        )),
        Some(HttpStreamKind::Bidi) if method != support.bidi_method => Err(format!(
            "@bidi_stream method '{}' must use {}",
            op_name, support.bidi_method
        )),
        _ => Ok(()),
    }
}

fn stream_codec_name(codec: HttpStreamCodec) -> &'static str {
    match codec {
        HttpStreamCodec::Sse => "SSE",
        HttpStreamCodec::Ndjson => "NDJSON",
    }
}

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
    validate_http_stream_method(
        &op.meta.name,
        op.meta.stream.kind,
        op.meta.method.as_str(),
        target_support,
    )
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
