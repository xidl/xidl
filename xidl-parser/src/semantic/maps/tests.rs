use super::{MapKind, MapOrigin, MapSource, MapSourceUnit, MapSources};
use crate::hir::Specification;

fn parse(source: &str) -> Specification {
    let typed = crate::parser::parser_text(source).expect("parse IDL");
    crate::pipeline::Pipeline::lower_spec_default(typed).expect("lower HIR")
}

fn parse_source(source: &str) -> Specification {
    let typed = crate::parser::parser_text(source).expect("parse IDL");
    let mut resolver = crate::parser::FsIncludeResolver;
    crate::pipeline::Pipeline::lower_source_spec(
        typed,
        std::path::Path::new("maps.idl"),
        &mut resolver,
    )
    .expect("lower source HIR")
}

fn record_sources(source: &str) -> MapSources {
    let spec = parse(source);
    let mut sources = MapSources::default();
    sources.record(&spec, &MapSources::default());
    sources
}

#[test]
fn direct_map_typedefs_and_aliases_track_canonical_origins() {
    let sources = record_sources(
        r#"
        typedef long PlainCount;
        enum Marker { A };
        typedef map<string, long> Labels;
        typedef map<string, long> LabelArray[4];
        typedef Labels MoreLabels;
        module nested {
            typedef ::MoreLabels GlobalLabels;
        };
        "#,
    );

    assert!(!sources.is_empty());
    assert!(sources.get("PlainCount").is_none());
    assert!(sources.get("LabelArray").is_none());
    assert_eq!(
        sources.get("Labels"),
        Some(&MapSource {
            kind: MapKind::Map,
            origin: None,
        })
    );
    assert_eq!(
        sources.get("MoreLabels"),
        Some(&MapSource {
            kind: MapKind::Map,
            origin: Some(MapOrigin {
                path: vec!["Labels".to_string()],
                unit: None,
            }),
        })
    );
    assert_eq!(
        sources.get("nested::GlobalLabels"),
        Some(&MapSource {
            kind: MapKind::Map,
            origin: Some(MapOrigin {
                path: vec!["Labels".to_string()],
                unit: None,
            }),
        })
    );
}

#[test]
fn inline_struct_typedefs_propagate_record_origins() {
    let sources = record_sources(
        r#"
        typedef struct InlineMapRecord {
            @flatten map<string, string> attrs;
        } InlineMapAlias;
        typedef struct PlainInline {
            string id;
        } PlainInlineAlias;
        "#,
    );

    assert_eq!(
        sources.get("InlineMapRecord"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: None,
        })
    );
    assert_eq!(
        sources.get("InlineMapAlias"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: Some(MapOrigin {
                path: vec!["InlineMapRecord".to_string()],
                unit: None,
            }),
        })
    );
    assert!(sources.get("PlainInline").is_none());
    assert!(sources.get("PlainInlineAlias").is_none());
}

#[test]
fn flattened_and_skipped_fields_control_record_promotion() {
    let sources = record_sources(
        r#"
        typedef map<string, string> Extra;
        struct Plain {
            string id;
        };
        struct OrdinaryMap {
            map<string, string> attrs;
        };
        struct FlattenedMap {
            @flatten map<string, string> attrs;
        };
        struct FlattenedAlias {
            @flatten Extra attrs;
        };
        struct FlattenedPlain {
            @flatten Plain plain;
            @flatten string scalar;
        };
        struct SkippedFlatten {
            @skip @flatten map<string, string> attrs;
        };
        struct ArrayFlatten {
            @flatten map<string, string> attrs[2];
        };
        "#,
    );

    assert!(sources.get("Plain").is_none());
    assert!(sources.get("OrdinaryMap").is_none());
    assert!(sources.get("FlattenedPlain").is_none());
    assert!(sources.get("SkippedFlatten").is_none());
    assert!(sources.get("ArrayFlatten").is_none());
    assert_eq!(
        sources.get("FlattenedMap"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: None,
        })
    );
    assert_eq!(
        sources.get("FlattenedAlias"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: None,
        })
    );
}

#[test]
fn struct_inheritance_promotes_map_carrying_ancestors() {
    let sources = record_sources(
        r#"
        struct PlainBase {
            string id;
        };
        struct PlainChild : PlainBase {
            string name;
        };
        struct MapBase {
            @flatten map<string, long> extra;
        };
        struct MapChild : MapBase {
            string name;
        };
        struct MapGrandChild : MapChild {
            long count;
        };
        "#,
    );

    assert!(sources.get("PlainBase").is_none());
    assert!(sources.get("PlainChild").is_none());
    for name in ["MapBase", "MapChild", "MapGrandChild"] {
        assert_eq!(
            sources.get(name),
            Some(&MapSource {
                kind: MapKind::Record,
                origin: None,
            }),
            "{name}"
        );
    }
}

#[test]
fn cyclic_aliases_and_self_flattening_records_terminate_cleanly() {
    let spec = parse_source(
        r#"
        typedef Second First;
        typedef First Second;
        typedef MissingType UnresolvedAlias;
        struct Loop {
            @flatten Loop next;
        };
        "#,
    );
    let mut sources = MapSources::default();
    sources.record(&spec, &MapSources::default());

    assert!(sources.is_empty());
    assert!(sources.get("First").is_none());
    assert!(sources.get("Second").is_none());
    assert!(sources.get("UnresolvedAlias").is_none());
    assert!(sources.get("Loop").is_none());
}

#[test]
fn bind_qualifies_unversioned_versioned_and_reexported_units() {
    let shared = record_sources(
        r#"
        module v1 {
            typedef map<string, string> Headers;
            typedef Headers HeaderAlias;
        };
        typedef map<string, long> UnversionedMap;
        "#,
    );

    let mut imports = MapSources::default();
    assert!(imports.is_empty());
    imports.bind("shared", &shared, |head| head == "v1");

    assert_eq!(
        imports.get("shared::v1::Headers"),
        Some(&MapSource {
            kind: MapKind::Map,
            origin: Some(MapOrigin {
                path: vec!["v1".to_string(), "Headers".to_string()],
                unit: Some(MapSourceUnit {
                    prefix: "shared".to_string(),
                    version: Some("v1".to_string()),
                }),
            }),
        })
    );
    assert_eq!(
        imports.get("shared::v1::HeaderAlias"),
        Some(&MapSource {
            kind: MapKind::Map,
            origin: Some(MapOrigin {
                path: vec!["v1".to_string(), "Headers".to_string()],
                unit: Some(MapSourceUnit {
                    prefix: "shared".to_string(),
                    version: Some("v1".to_string()),
                }),
            }),
        })
    );
    assert_eq!(
        imports.get("shared::UnversionedMap"),
        Some(&MapSource {
            kind: MapKind::Map,
            origin: Some(MapOrigin {
                path: vec!["UnversionedMap".to_string()],
                unit: Some(MapSourceUnit {
                    prefix: "shared".to_string(),
                    version: None,
                }),
            }),
        })
    );

    let consumer_spec = parse_source(
        r#"
        typedef shared::v1::Headers LocalHeaders;
        struct Envelope {
            @flatten shared::UnversionedMap attrs;
        };
        "#,
    );
    let mut consumer = MapSources::default();
    consumer.record(&consumer_spec, &imports);

    assert_eq!(
        consumer.get("LocalHeaders"),
        imports.get("shared::v1::Headers")
    );
    assert_eq!(
        consumer.get("Envelope"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: None,
        })
    );

    let mut reexported = MapSources::default();
    reexported.bind("consumer", &consumer, |_| false);
    assert_eq!(
        reexported.get("consumer::LocalHeaders"),
        imports.get("shared::v1::Headers")
    );
    assert_eq!(
        reexported.get("consumer::Envelope"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: Some(MapOrigin {
                path: vec!["Envelope".to_string()],
                unit: Some(MapSourceUnit {
                    prefix: "consumer".to_string(),
                    version: None,
                }),
            }),
        })
    );
}

#[test]
fn serde_wire_format_matches_transparent_compact_schema() {
    let sources = record_sources(
        r#"
        typedef map<string, string> Labels;
        typedef Labels LabelAlias;
        struct RecordWithMap {
            @flatten Labels labels;
        };
        "#,
    );
    let mut bound = MapSources::default();
    bound.bind("dep", &sources, |_| false);

    let local_json = serde_json::to_value(&sources).expect("serialize local maps");
    assert_eq!(
        local_json,
        serde_json::json!({
            "Labels": { "kind": "map" },
            "LabelAlias": { "kind": "map", "origin": { "path": ["Labels"] } },
            "RecordWithMap": { "kind": "record" }
        })
    );

    let bound_json = serde_json::to_value(&bound).expect("serialize bound maps");
    assert_eq!(
        bound_json["dep::Labels"],
        serde_json::json!({
            "kind": "map",
            "origin": {
                "path": ["Labels"],
                "unit": { "prefix": "dep" }
            }
        })
    );

    let roundtrip: MapSources = serde_json::from_value(bound_json).expect("deserialize bound maps");
    assert_eq!(roundtrip, bound);

    let mut versioned = MapSources::default();
    versioned.bind(
        "dep",
        &record_sources("module v1 { typedef map<string, string> Labels; };"),
        |head| head == "v1",
    );
    assert_eq!(
        serde_json::to_value(&versioned).expect("serialize versioned bound maps"),
        serde_json::json!({
            "dep::v1::Labels": {
                "kind": "map",
                "origin": {
                    "path": ["v1", "Labels"],
                    "unit": { "prefix": "dep", "version": "v1" }
                }
            }
        })
    );

    let transitive = record_sources(
        r#"
        struct Inner { @flatten map<string, string> attrs; };
        struct Outer { @flatten Inner inner; };
        typedef Inner InnerAlias;
        "#,
    );
    assert_eq!(
        transitive.get("Outer"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: None,
        })
    );
    assert_eq!(
        transitive.get("InnerAlias"),
        Some(&MapSource {
            kind: MapKind::Record,
            origin: Some(MapOrigin {
                path: vec!["Inner".to_string()],
                unit: None,
            }),
        })
    );
}
