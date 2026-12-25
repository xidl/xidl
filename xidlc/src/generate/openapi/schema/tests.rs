use super::SchemaScope;
use crate::error::IdlcResult;
use crate::generate::openapi::{scope, units};
use crate::openapi::RefOr;
use crate::openapi::schema::Schema;
use xidl_parser::hir;

fn schema_for_struct(members: &[hir::Member]) -> IdlcResult<RefOr<Schema>> {
    let doc_units = units::DocumentUnits::default();
    let names = scope::SchemaNames::collect(&hir::Specification(Vec::new()), &doc_units);
    SchemaScope::new(&names, &doc_units, scope::ReferenceStyle::Components).schema_for_fields(
        members,
        &[],
        &[],
    )
}

fn doc_annotation(text: &str) -> hir::Annotation {
    hir::Annotation::Builtin {
        name: "doc".to_string(),
        params: Some(hir::AnnotationParams::Raw(format!("\"{text}\""))),
    }
}

#[test]
fn schema_for_struct_applies_doc_to_fields() {
    let member = hir::Member {
        constraints: None,
        annotations: vec![doc_annotation("field doc")],
        ty: hir::TypeSpec::IntegerType(hir::IntegerType::I32),
        ident: vec![hir::Declarator::SimpleDeclarator(hir::SimpleDeclarator(
            "value".to_string(),
        ))],
        default: None,
        field_id: None,
        recursive: false,
    };
    let schema = schema_for_struct(&[member]).expect("schema");
    let RefOr::T(Schema::Object(object)) = schema else {
        panic!("expected object schema");
    };
    let Some(prop) = object.properties.get("value") else {
        panic!("missing value property");
    };
    let RefOr::T(Schema::Object(prop_obj)) = prop else {
        panic!("expected object property schema");
    };
    assert_eq!(prop_obj.description.as_deref(), Some("field doc"));
}
