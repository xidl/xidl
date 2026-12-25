use crate::hir::{self, is_skipped};
use std::collections::HashMap;

pub(crate) mod sources;
use sources::ParameterSources;

use super::validate::{
    HttpParamDirection, validate_cookie_name, validate_header_name, validate_projected_param,
};
use super::{HttpParam, HttpParamKind, RestHirResult};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct ProjectedParams {
    pub(super) request_params: Vec<HttpParam>,
    pub(super) response_params: Vec<HttpParam>,
    pub(super) path_binding_count: HashMap<String, usize>,
    pub(super) query_binding_count: HashMap<String, usize>,
}

impl ProjectedParams {
    fn push(&mut self, projected: HttpParam, direction: HttpParamDirection) {
        if matches!(
            direction,
            HttpParamDirection::In | HttpParamDirection::InOut
        ) {
            match projected.kind {
                HttpParamKind::Path => {
                    *self
                        .path_binding_count
                        .entry(projected.wire_name.clone())
                        .or_insert(0) += 1;
                }
                HttpParamKind::Query => {
                    *self
                        .query_binding_count
                        .entry(projected.wire_name.clone())
                        .or_insert(0) += 1;
                }
                HttpParamKind::Header | HttpParamKind::Cookie | HttpParamKind::Body => {}
            }
            self.request_params.push(projected.clone());
        }
        if matches!(
            direction,
            HttpParamDirection::Out | HttpParamDirection::InOut
        ) {
            self.response_params.push(projected);
        }
    }
}

pub(super) fn project_params(
    op: &hir::OpDcl,
    sources: &ParameterSources,
) -> RestHirResult<ProjectedParams> {
    let params = op
        .parameter
        .as_ref()
        .map(|value| value.0.as_slice())
        .unwrap_or(&[]);
    let mut projected_params = ProjectedParams::default();

    for param in params {
        if is_skipped(&param.annotations) {
            continue;
        }
        let direction = hir::ParamAttribute::direction(param.attr.as_ref());
        let projected = sources.project(param)?;
        if matches!(projected.kind, HttpParamKind::Header) {
            validate_header_name(&projected.wire_name, &projected.name)?;
        }
        if matches!(projected.kind, HttpParamKind::Cookie) {
            validate_cookie_name(&projected.wire_name, &projected.name)?;
        }
        validate_projected_param(&op.ident, &projected, direction, &sources.route_path_names)?;
        projected_params.push(projected, direction);
    }

    HttpParam::validate_unique_inputs(&projected_params.request_params, &op.ident)?;
    Ok(projected_params)
}

impl HttpParam {
    fn validate_unique_inputs(params: &[Self], operation: &str) -> RestHirResult<()> {
        for (index, first) in params.iter().enumerate() {
            for second in &params[index + 1..] {
                let same_name = if first.kind == HttpParamKind::Header {
                    first.wire_name.eq_ignore_ascii_case(&second.wire_name)
                } else {
                    first.wire_name == second.wire_name
                };
                if first.kind == second.kind && same_name {
                    return Err(format!(
                        "operation '{operation}' binds inputs '{}' and '{}' to the same {:?} wire name '{}'",
                        first.name, second.name, first.kind, first.wire_name
                    ));
                }
            }
        }
        Ok(())
    }
}
