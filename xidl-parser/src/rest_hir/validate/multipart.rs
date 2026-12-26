//! Validation rules for `@request("multipart")` HTTP operations.

use super::super::semantics::HttpStreamKind;
use super::super::{HttpParam, HttpParamKind, RestHirResult};

pub(in crate::rest_hir) struct MultipartValidationInput<'a> {
    pub(in crate::rest_hir) op_name: &'a str,
    pub(in crate::rest_hir) request_content_type: Option<&'a str>,
    pub(in crate::rest_hir) stream_kind: Option<HttpStreamKind>,
    pub(in crate::rest_hir) request_params: &'a [HttpParam],
}

impl MultipartValidationInput<'_> {
    pub(in crate::rest_hir) fn validate(self) -> RestHirResult<()> {
        let is_multipart = self.request_content_type.is_some_and(|ct| {
            xidl_http::canonical_media_type(ct) == xidl_http::MIME_MULTIPART_FORM_DATA
        });
        if !is_multipart {
            return Ok(());
        }
        if matches!(
            self.stream_kind,
            Some(HttpStreamKind::Client | HttpStreamKind::Bidi)
        ) {
            return Err(format!(
                "@request(\"multipart\") cannot be combined with streaming on method '{}'",
                self.op_name
            ));
        }
        if let Some(param) = self
            .request_params
            .iter()
            .find(|param| matches!(param.kind, HttpParamKind::Body) && param.flatten)
        {
            return Err(format!(
                "@request(\"multipart\") does not support @flatten on body parameter '{}' of method '{}'",
                param.name, self.op_name
            ));
        }
        Ok(())
    }
}
