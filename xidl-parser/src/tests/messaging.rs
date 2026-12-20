use crate::{hir, parser::parser_text, versioning::VersioningRecord};

const SOURCE: &str = include_str!("../../../bdd/features/data/relay_messaging/relay_messaging.idl");

fn lower(source: &str) -> hir::Specification {
    crate::pipeline::Pipeline::lower_typed_ast(
        parser_text(source).expect("messaging syntax"),
        Default::default(),
        "relay_messaging.idl",
    )
    .expect("messaging HIR")
}

#[test]
fn five_version_business_map_preserves_direct_declaration_boundaries() {
    let specification = lower(SOURCE);
    let record = VersioningRecord::analyze(&specification).unwrap().unwrap();
    assert_eq!(record.timeline().iter().count(), 5);
    let map = crate::semantic::Analysis::default()
        .version_map_from_spec(
            &specification,
            &record,
            crate::versioning::map::MapOptions {
                contract: "relay_messaging.idl".to_string(),
                include_http_operations: true,
                integer_imports: Default::default(),
            },
        )
        .unwrap();
    assert_eq!(map.format, 2);
    assert_eq!(map.steps.len(), 4);
    let replacement = &map.steps[0].operations["Relay::Messages.legacy_send"];
    assert_ne!(
        replacement.from.as_ref().unwrap()["declaration_id"],
        replacement.to.as_ref().unwrap()["declaration_id"]
    );
    assert!(
        !map.steps[1].types.contains_key("Relay::Participant"),
        "map contains direct facts only"
    );
    let current = map.steps[2].operations["Relay::Messages.edit"]
        .to
        .as_ref()
        .unwrap();
    assert_eq!(
        current["parameters"]["header:Idempotency-Key"]["wire_name"],
        "Idempotency-Key"
    );
    assert!(
        !map.steps[0].types["Relay::Message"]
            .members
            .contains_key("internal_trace")
    );
}
