use super::*;
use crate::hir::{Annotation, AnnotationParams};

fn builtin(name: &str, raw: &str) -> Annotation {
    Annotation::Builtin {
        name: name.to_string(),
        params: Some(AnnotationParams::Raw(raw.to_string())),
    }
}

fn bare(name: &str) -> Annotation {
    Annotation::Builtin {
        name: name.to_string(),
        params: None,
    }
}

#[test]
fn http_stream_config_infers_defaults_and_validates_annotations() {
    assert_eq!(
        http_stream_config(&[bare("server_stream")]).expect("server config"),
        HttpStreamConfig {
            kind: Some(HttpStreamKind::Server),
            codec: HttpStreamCodec::Sse,
        }
    );
    assert_eq!(
        http_stream_config(&[bare("client_stream")]).expect("client config"),
        HttpStreamConfig {
            kind: Some(HttpStreamKind::Client),
            codec: HttpStreamCodec::Ndjson,
        }
    );
    assert_eq!(
        http_stream_config(&[bare("bidi_stream")]).expect("bidi config"),
        HttpStreamConfig {
            kind: Some(HttpStreamKind::Bidi),
            codec: HttpStreamCodec::Ndjson,
        }
    );
    assert_eq!(
        http_stream_config(&[bare("server_stream"), builtin("stream_codec", "\"ndjson\"")])
            .expect("explicit ndjson override"),
        HttpStreamConfig {
            kind: Some(HttpStreamKind::Server),
            codec: HttpStreamCodec::Ndjson,
        }
    );
    assert_eq!(
        http_stream_config(&[bare("stream_codec")]).expect("bare stream_codec default"),
        HttpStreamConfig {
            kind: None,
            codec: HttpStreamCodec::Sse,
        }
    );
    assert_eq!(
        http_stream_config(&[builtin("stream_codec", "\"ndjson\"")]).expect("codec only"),
        HttpStreamConfig {
            kind: None,
            codec: HttpStreamCodec::Ndjson,
        }
    );

    let invalid =
        http_stream_config(&[builtin("stream_codec", "\"xml\"")]).expect_err("invalid codec");
    assert!(invalid.contains("unsupported @stream_codec value"));

    let conflict =
        http_stream_config(&[bare("server_stream"), bare("client_stream")]).expect_err("conflict");
    assert!(conflict.contains("mutually exclusive"));
}
