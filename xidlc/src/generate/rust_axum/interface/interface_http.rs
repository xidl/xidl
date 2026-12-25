use crate::generate::rust_axum::interface::{ApiKeyContext, CorsLayerContext, DeprecatedContext};
use xidl_parser::rest_hir::HttpParameterLocation;
use xidl_parser::rest_hir::{
    HttpMethod, HttpOperation,
    semantics::{
        DeprecatedInfo, HttpCorsProfile, HttpSecurityOrigin, HttpSecurityProfile,
        HttpSecurityRequirement,
    },
};

pub(crate) fn deprecated_context_from_http(http_op: &HttpOperation) -> DeprecatedContext {
    let info = http_op.meta.deprecated.as_ref();
    let deprecated = info.as_ref().map(|value| value.deprecated).unwrap_or(false);
    let since = info.as_ref().and_then(|value| value.since.clone());
    let after = info.as_ref().and_then(|value| value.after.clone());
    let note = info.map(DeprecatedInfo::note);
    DeprecatedContext {
        deprecated,
        since,
        after,
        note,
    }
}

pub(crate) fn cors_layer(http_op: &HttpOperation) -> Option<CorsLayerContext> {
    let cors = http_op.meta.cors.as_ref()?;
    let (any_origin, origins) = match cors {
        HttpCorsProfile::Any => (true, Vec::new()),
        HttpCorsProfile::Origins(origins) => (false, origins.clone()),
    };
    Some(CorsLayerContext {
        any_origin,
        origins,
        method: reqwest_method_code(http_op.meta.method),
    })
}

pub(crate) struct SecurityContext {
    pub(crate) has_basic_auth: bool,
    pub(crate) has_bearer_auth: bool,
    pub(crate) api_key_requirements: Vec<ApiKeyContext>,
    pub(crate) auth_source_interface: bool,
    pub(crate) auth_source_method: bool,
    pub(crate) auth_kind: &'static str,
}

impl SecurityContext {
    /// Returns whether any HTTP authentication requirement applies.
    pub(crate) fn has_auth(&self) -> bool {
        self.has_basic_auth || self.has_bearer_auth || !self.api_key_requirements.is_empty()
    }
}

pub(crate) fn security_context(profile: &Option<HttpSecurityProfile>) -> SecurityContext {
    let (security, auth_source_interface, auth_source_method) = match profile {
        None => (None, false, false),
        Some(HttpSecurityProfile {
            origin,
            requirements,
        }) => (
            Some(requirements.clone()),
            matches!(origin, HttpSecurityOrigin::Interface),
            matches!(origin, HttpSecurityOrigin::Method),
        ),
    };
    let has_basic_auth = security
        .as_ref()
        .map(|reqs| {
            reqs.iter()
                .any(|req| matches!(req, HttpSecurityRequirement::HttpBasic))
        })
        .unwrap_or(false);
    let has_bearer_auth = security
        .as_ref()
        .map(|reqs| {
            reqs.iter()
                .any(|req| matches!(req, HttpSecurityRequirement::HttpBearer))
        })
        .unwrap_or(false);
    let api_key_requirements = security
        .as_ref()
        .map(|reqs| {
            reqs.iter()
                .filter_map(|req| match req {
                    HttpSecurityRequirement::ApiKey { location, name } => Some(ApiKeyContext {
                        location: api_key_location(location).to_string(),
                        name: name.clone(),
                    }),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let auth_kind = if has_basic_auth && !has_bearer_auth && api_key_requirements.is_empty() {
        "basic"
    } else if has_bearer_auth && !has_basic_auth && api_key_requirements.is_empty() {
        "bearer"
    } else if api_key_requirements.len() == 1 && !has_basic_auth && !has_bearer_auth {
        "api_key"
    } else if has_basic_auth || has_bearer_auth || !api_key_requirements.is_empty() {
        "client"
    } else {
        "none"
    };

    SecurityContext {
        has_basic_auth,
        has_bearer_auth,
        api_key_requirements,
        auth_source_interface,
        auth_source_method,
        auth_kind,
    }
}

fn api_key_location(location: &HttpParameterLocation) -> &'static str {
    match location {
        HttpParameterLocation::Header => "Header",
        HttpParameterLocation::Query => "Query",
        HttpParameterLocation::Cookie => "Cookie",
    }
}

pub(crate) fn http_method_code(method: HttpMethod) -> String {
    match method {
        HttpMethod::Get => "HttpMethod::Get".to_string(),
        HttpMethod::Post => "HttpMethod::Post".to_string(),
        HttpMethod::Put => "HttpMethod::Put".to_string(),
        HttpMethod::Patch => "HttpMethod::Patch".to_string(),
        HttpMethod::Delete => "HttpMethod::Delete".to_string(),
        HttpMethod::Head => "HttpMethod::Head".to_string(),
        HttpMethod::Options => "HttpMethod::Options".to_string(),
    }
}

pub(crate) fn http_method_fn(method: HttpMethod) -> String {
    method.as_lower_str().to_string()
}

pub(crate) fn reqwest_method_code(method: HttpMethod) -> String {
    method.as_str().to_string()
}
