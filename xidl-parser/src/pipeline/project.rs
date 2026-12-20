use super::{HirProjectionKind, Pipeline, ProjectedHir, ProjectionRequest, VersionedProjection};
use crate::error::ParserResult;
use crate::hir::{ParserProperties, Specification, VersionParameter};
use crate::jsonrpc_hir;
use crate::rest_hir;
use crate::semantic;
use crate::versioning::{self, VersionDef, VersioningRecord};
use serde_json::Value;

impl Pipeline {
    pub(super) fn build_versioned_projections(
        source: &Specification,
        record: &VersioningRecord,
        request: &ProjectionRequest<'_>,
    ) -> ParserResult<Vec<VersionedProjection>> {
        let versions = versioning::selected_versions(request.selection, record)?;
        let version_parameter = record.parameter();
        let version_values = |defs: &[VersionDef]| {
            defs.iter()
                .filter(|_| version_parameter.is_some())
                .map(|def| (def.ident.clone(), def.value.clone()))
                .collect::<Vec<_>>()
        };
        match request.layout {
            versioning::VersionLayout::Merged => {
                let selected = versions
                    .iter()
                    .filter_map(|version| record.timeline().get(*version).cloned())
                    .collect::<Vec<_>>();
                let values = version_values(&selected);
                let spec = record.merge_source(source, &versions)?;
                let spec = request
                    .analysis
                    .finalize_projection(spec, request.integer_imports)?;
                Ok(vec![VersionedProjection {
                    versions: selected,
                    version: None,
                    hir: Self::project_hir(spec, request.properties, version_parameter, values)?,
                }])
            }
            versioning::VersionLayout::PerVersion => {
                let mut projections = Vec::new();
                for version in versions {
                    let spec = record.project_source(source, version)?;
                    let definition = record.timeline().get(version).cloned();
                    let spec = request
                        .analysis
                        .finalize_projection(spec, request.integer_imports)
                        .map_err(|error| match &definition {
                            Some(def) => crate::error::ParseError::Message(format!(
                                "version '{}': {error}",
                                def.ident
                            )),
                            None => error,
                        })?;
                    let values = definition
                        .iter()
                        .filter(|_| version_parameter.is_some())
                        .map(|def| (def.ident.clone(), def.value.clone()))
                        .collect();
                    projections.push(VersionedProjection {
                        versions: definition.clone().into_iter().collect(),
                        version: definition,
                        hir: Self::project_hir(
                            spec,
                            request.properties,
                            version_parameter,
                            values,
                        )?,
                    });
                }
                Ok(projections)
            }
        }
    }

    pub(super) fn project_hir(
        spec: Specification,
        properties: &ParserProperties,
        version_parameter: Option<&VersionParameter>,
        version_values: Vec<(String, String)>,
    ) -> ParserResult<ProjectedHir> {
        match Self::hir_projection_kind(properties) {
            HirProjectionKind::Rpc => Ok(ProjectedHir::Rpc(spec)),
            HirProjectionKind::Http => {
                let options = rest_hir::ProjectOptions {
                    version_parameter: version_parameter.cloned(),
                    version_values,
                };
                rest_hir::project_with_options(&spec, &options).map(ProjectedHir::Http)
            }
            HirProjectionKind::JsonRpc => jsonrpc_hir::project(&spec).map(ProjectedHir::JsonRpc),
        }
    }

    pub(super) fn hir_projection_kind(properties: &ParserProperties) -> HirProjectionKind {
        match properties.get("hir_kind").and_then(Value::as_str) {
            Some(value) if value.eq_ignore_ascii_case("http") => HirProjectionKind::Http,
            Some(value)
                if value.eq_ignore_ascii_case("jsonrpc")
                    || value.eq_ignore_ascii_case("json-rpc") =>
            {
                HirProjectionKind::JsonRpc
            }
            _ => HirProjectionKind::Rpc,
        }
    }
}

impl semantic::Analysis {
    pub(super) fn finalize_projection(
        &self,
        mut spec: Specification,
        imports: &semantic::IntegerImports,
    ) -> ParserResult<Specification> {
        semantic::IntegerDeclarations::normalize(&mut spec, imports)?;
        self.finalize(spec, imports)
    }

    pub(super) fn finalize(
        &self,
        mut spec: Specification,
        imports: &semantic::IntegerImports,
    ) -> ParserResult<Specification> {
        self.run(&mut spec, imports)?;
        Ok(spec)
    }
}
