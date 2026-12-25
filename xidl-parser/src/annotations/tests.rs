use std::collections::BTreeSet;

use super::{
    AnnotationDefinition, AnnotationKind, ArgumentShape, BUILTIN_ANNOTATIONS, PASSTHROUGH_TARGETS,
    Site,
};

#[test]
fn lookup_matches_canonical_case_and_hyphenated_spellings() {
    let definition = AnnotationDefinition::lookup("CLIENT-STREAM")
        .expect("client-stream should resolve through the hyphen alias");
    assert_eq!(definition.name, "client_stream");
    assert_eq!(definition.kind, AnnotationKind::ClientStream);
    assert_eq!(
        AnnotationDefinition::lookup("Client_Stream").map(|entry| entry.kind),
        Some(AnnotationKind::ClientStream)
    );
    assert_eq!(
        AnnotationKind::from_name("CLIENT-STREAM"),
        Some(AnnotationKind::ClientStream)
    );
    for unknown in [
        "",
        "unknown-annotation",
        "doc",
        "client--stream",
        "@optional",
    ] {
        assert!(AnnotationDefinition::lookup(unknown).is_none(), "{unknown}");
        assert!(AnnotationKind::from_name(unknown).is_none(), "{unknown}");
    }
}

#[test]
fn http_predicate_covers_transport_annotations_without_a_parallel_name_list() {
    for name in [
        "get",
        "path",
        "body",
        "http_basic",
        "request",
        "server_stream",
        "stream_codec",
        "upgrade",
        "cors",
    ] {
        let kind = AnnotationKind::from_name(name).expect("known HTTP annotation");
        assert!(kind.is_http(), "{name}");
    }
    assert!(!AnnotationKind::Optional.is_http());
    assert!(!AnnotationKind::Deprecated.is_http());
}

#[test]
fn passthrough_matches_target_prefixes_case_insensitively() {
    for target in PASSTHROUGH_TARGETS {
        assert!(AnnotationDefinition::is_passthrough(&format!(
            "{target}-attr"
        )));
        assert!(AnnotationDefinition::is_passthrough(&format!(
            "{}_attr",
            target.to_ascii_uppercase()
        )));
        assert!(!AnnotationDefinition::is_passthrough(target));
    }
    for name in [
        "rust-derive",
        "RUST_derive",
        "ts-special",
        "TS_special",
        "rust-",
        "ts_",
    ] {
        assert!(AnnotationDefinition::is_passthrough(name), "{name}");
    }
    for name in ["relay_audit", "rust", "ts", "typescript", ""] {
        assert!(!AnnotationDefinition::is_passthrough(name), "{name}");
    }
}

#[test]
fn placement_rules_distinguish_restricted_and_universal_sites() {
    let optional = AnnotationDefinition::lookup("optional").expect("optional exists");
    assert!(optional.allows(Site::Member));
    assert!(optional.allows(Site::Parameter));
    assert!(!optional.allows(Site::Module));

    let verbatim = AnnotationDefinition::lookup("verbatim").expect("verbatim exists");
    assert!(verbatim.allows(Site::Module));
    assert!(verbatim.allows(Site::Attribute));
}

#[test]
fn builtin_table_is_unique_and_consistent_with_lookups() {
    let mut names = BTreeSet::new();
    for definition in BUILTIN_ANNOTATIONS {
        assert!(
            names.insert(definition.name),
            "duplicate built-in annotation: {}",
            definition.name
        );
        assert_eq!(
            AnnotationDefinition::lookup(definition.name).map(|entry| entry.name),
            Some(definition.name)
        );
        assert_eq!(
            AnnotationKind::from_name(definition.name),
            Some(definition.kind)
        );
    }
}

#[test]
fn argument_shapes_and_lifecycle_kinds_remain_typed() {
    let upgrade = AnnotationDefinition::lookup("upgrade").expect("upgrade exists");
    assert_eq!(
        upgrade.arguments,
        ArgumentShape::Named {
            required: &["protocol"],
            optional: &["codec", "subprotocol", "heartbeat", "max_message"],
        }
    );

    let lifecycle_names: BTreeSet<_> = BUILTIN_ANNOTATIONS
        .iter()
        .filter(|entry| entry.kind.is_lifecycle())
        .map(|entry| entry.name)
        .collect();
    assert_eq!(
        lifecycle_names,
        BTreeSet::from(["added", "removed", "version"])
    );
}
