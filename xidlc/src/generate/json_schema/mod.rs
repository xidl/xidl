//! Standalone JSON Schema documents over the same projected declarations as OpenAPI.

mod id_template;

use super::openapi::ComponentSchemas;
use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::{
    Artifact, ArtifactFile, Codegen, CodegenInput, JSON_SCHEMA_ID_PROPERTY, RpcError,
};
use crate::openapi::{RefOr, schema::Schema};
use crate::units::{IMPORT_PROPERTY, UnitGraph};
use id_template::IdTemplate;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;
use xidl_parser::hir::ParserProperties;
use xidl_parser::versioning::API_VERSION_PROPERTY;

pub(crate) struct JsonSchemaCodegen;

/// A document and its imported references must use exactly the same file name.
pub(super) struct JsonSchemaFilename;

impl JsonSchemaFilename {
    pub(super) fn render(unit: &str, version: Option<&str>) -> String {
        match version {
            Some(version) => format!("{unit}.{version}.schema.json"),
            None => format!("{unit}.schema.json"),
        }
    }
}

#[derive(Serialize)]
struct JsonSchemaDocument {
    #[serde(rename = "$schema")]
    dialect: &'static str,
    #[serde(rename = "$id", skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(rename = "$defs")]
    definitions: BTreeMap<String, RefOr<Schema>>,
}

impl JsonSchemaCodegen {
    /// Dependencies are emitted first. Reject an ambiguous identifier before writing them.
    pub(super) fn validate_graph(graph: &UnitGraph, props: &ParserProperties) -> IdlcResult<()> {
        if !props.contains_key(JSON_SCHEMA_ID_PROPERTY) {
            return Ok(());
        }
        if let Some(import) = graph.units().iter().flat_map(|unit| unit.imports()).next() {
            return Err(Self::import_error(import.prefix()));
        }
        if graph.units().len() > 1 {
            return Err(IdlcError::rpc(
                "json-schema --id requires a single input unit",
            ));
        }
        Ok(())
    }

    fn import_error(unit: &str) -> IdlcError {
        IdlcError::rpc(format!(
            "json-schema --id cannot name imported unit '{unit}'"
        ))
    }

    fn document_id(props: &ParserProperties, version: Option<&str>) -> IdlcResult<Option<String>> {
        let Some(value) = props.get(JSON_SCHEMA_ID_PROPERTY) else {
            return Ok(None);
        };
        // Source-based generation can supply imports directly, without a unit graph.
        if let Some(unit) = props
            .get(IMPORT_PROPERTY)
            .and_then(|imports| imports.get(0))
            .and_then(|unit| unit.get("prefix"))
            .and_then(serde_json::Value::as_str)
        {
            return Err(Self::import_error(unit));
        }
        let template = value
            .as_str()
            .ok_or_else(|| IdlcError::rpc("json-schema --id must be a URI template"))?;
        IdTemplate::parse(template)?
            .render(version, props)
            .map(Some)
    }
}

impl Codegen for JsonSchemaCodegen {
    fn get_engine_version(&self) -> Result<String, RpcError> {
        Ok("*".to_owned())
    }

    fn get_properties(&self) -> Result<ParserProperties, RpcError> {
        Ok(ComponentSchemas::projection_properties())
    }

    fn generate(
        &self,
        input: CodegenInput,
        path: String,
        props: ParserProperties,
    ) -> Result<Vec<Artifact>, RpcError> {
        let hir = input.try_into_rest_hir()?;
        let version = props
            .get(API_VERSION_PROPERTY)
            .and_then(serde_json::Value::as_str);
        let document = JsonSchemaDocument {
            dialect: "https://json-schema.org/draft/2020-12/schema",
            id: Self::document_id(&props, version)?,
            definitions: ComponentSchemas::definitions(&hir.spec, &props, version)?,
        };
        let stem = Path::new(&path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| IdlcError::rpc(format!("json-schema: invalid input path '{path}'")))?;
        Ok(vec![Artifact::new_file(ArtifactFile {
            path: JsonSchemaFilename::render(stem, version),
            content: serde_json::to_string_pretty(&document)?,
        })])
    }
}
