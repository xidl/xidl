use crate::error::IdlcResult;
use crate::generate::utils::stream::{RestStreamSupport, validate_rest_stream_target};
use xidl_parser::rest_hir::HttpOperation;
use xidl_parser::rest_hir::semantics::DeprecatedInfo;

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
    let note = info.map(DeprecatedInfo::note);
    DeprecatedContext {
        deprecated,
        since,
        after,
        note,
    }
}
