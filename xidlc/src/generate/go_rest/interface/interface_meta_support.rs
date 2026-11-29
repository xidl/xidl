use crate::error::IdlcResult;
use crate::generate::go_rest::HttpMethod;
use crate::generate::utils::stream::{RestStreamSupport, validate_rest_stream_target};
use xidl_parser::rest_hir::{HttpMethod as RestHirMethod, HttpOperation};

pub(super) fn validate_stream_support(op: &HttpOperation) -> IdlcResult<()> {
    validate_rest_stream_target(
        op,
        RestStreamSupport {
            target: "go-rest",
            supports_bidi: true,
            requires_json_websocket: true,
            supports_raw_upgrade: false,
        },
    )
}

pub(super) struct DeprecatedContext {
    pub(super) deprecated: bool,
    pub(super) since: Option<String>,
    pub(super) after: Option<String>,
    pub(super) note: Option<String>,
}

pub(super) fn deprecated_context(op: &HttpOperation) -> DeprecatedContext {
    let info = op.meta.deprecated.as_ref();
    let deprecated = info.as_ref().map(|value| value.deprecated).unwrap_or(false);
    let since = info.as_ref().and_then(|value| value.since.clone());
    let after = info.as_ref().and_then(|value| value.after.clone());
    let note = info.as_ref().map(|value| {
        let mut note = String::from("Deprecated.");
        if let Some(since) = &value.since {
            note.push_str(&format!(" Since {since}."));
        }
        if let Some(after) = &value.after {
            note.push_str(&format!(" After {after}."));
        }
        note
    });
    DeprecatedContext {
        deprecated,
        since,
        after,
        note,
    }
}

pub(super) fn http_method(method: RestHirMethod) -> HttpMethod {
    match method {
        RestHirMethod::Get => HttpMethod::Get,
        RestHirMethod::Post => HttpMethod::Post,
        RestHirMethod::Put => HttpMethod::Put,
        RestHirMethod::Patch => HttpMethod::Patch,
        RestHirMethod::Delete => HttpMethod::Delete,
        RestHirMethod::Head => HttpMethod::Head,
        RestHirMethod::Options => HttpMethod::Options,
    }
}
