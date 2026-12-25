use super::parse;
use crate::hir;
use crate::rest_hir::{HttpOperation, HttpOperationSource, project};

#[test]
fn preserves_passthrough_annotations_on_operations_and_attributes() {
    let spec = parse(
        r#"
            interface DeviceApi {
              @rust-allow(dead_code)
              @get(path="/ping")
              string ping();

              string plain();

              @rust_cfg(feature = "extra")
              @server_stream
              attribute string status;

              @rust-allow(unused)
              readonly attribute string version;
            };
            "#,
    );
    let doc = project(&spec).expect("http hir");
    let ops = &doc.interfaces[0].operations;
    assert_eq!(ops.len(), 6);

    let ping = &ops[0];
    assert_eq!(ping.meta.name, "ping");
    assert!(ping.meta.annotations.iter().any(|annotation| {
        hir::annotation_name(annotation) == Some("rust-allow")
            && matches!(
                hir::annotation_params(annotation),
                Some(hir::AnnotationParams::Raw(raw)) if raw == "dead_code"
            )
    }));
    let roundtrip_ping: HttpOperation =
        serde_json::from_value(serde_json::to_value(ping).expect("serialize ping"))
            .expect("deserialize ping");
    assert!(
        roundtrip_ping
            .meta
            .annotations
            .iter()
            .any(|annotation| hir::annotation_name(annotation) == Some("rust-allow"))
    );

    let plain = &ops[1];
    assert_eq!(plain.meta.name, "plain");
    assert!(plain.meta.annotations.is_empty());
    let plain_meta = serde_json::to_value(&plain.meta).expect("serialize plain meta");
    assert!(plain_meta.get("annotations").is_none());
    let decoded_plain: HttpOperation =
        serde_json::from_value(serde_json::to_value(plain).expect("serialize plain"))
            .expect("deserialize plain");
    assert!(decoded_plain.meta.annotations.is_empty());

    let expected_sources = [
        HttpOperationSource::AttributeGet,
        HttpOperationSource::AttributeSet,
        HttpOperationSource::AttributeWatch,
    ];
    for (attr_op, expected_source) in ops[2..5].iter().zip(expected_sources) {
        assert_eq!(attr_op.meta.source, expected_source);
        assert!(
            attr_op.meta.annotations.iter().any(|annotation| {
                hir::annotation_name(annotation) == Some("rust_cfg")
                    && hir::annotation_params(annotation)
                        .and_then(|params| {
                            hir::normalize_annotation_params(params).remove("feature")
                        })
                        .as_deref()
                        == Some("extra")
            }),
            "expected pass-through annotation on {}",
            attr_op.meta.name
        );
    }

    let version_get = &ops[5];
    assert_eq!(version_get.meta.source, HttpOperationSource::AttributeGet);
    assert!(
        version_get
            .meta
            .annotations
            .iter()
            .any(|annotation| hir::annotation_name(annotation) == Some("rust-allow"))
    );
}
