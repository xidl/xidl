//! Multipart form-data field classification and schema helpers for TypeScript REST.

use std::collections::BTreeMap;

use super::super::types::RestZodSchema;
use super::text_aliases::TextAliases;
use crate::generate::typescript::definition::contexts::TsType;
use xidl_parser::hir;
use xidl_parser::rest_hir::{HttpMultipartPartKind, HttpOperation, HttpRequestBodyShape};

/// Precomputed multipart part kinds for one TypeScript REST operation.
pub(super) struct MultipartFieldIndex<'a> {
    kinds: BTreeMap<&'a str, HttpMultipartPartKind>,
}

impl<'a> MultipartFieldIndex<'a> {
    pub(super) fn from_operation(op: &'a HttpOperation) -> Self {
        let mut kinds = BTreeMap::new();
        if op.http.request.body.is_multipart()
            && let HttpRequestBodyShape::Object { fields } = &op.http.request.body.shape
        {
            for field in fields {
                kinds.insert(field.source_param.as_str(), field.resolved_multipart_kind());
            }
        }
        Self { kinds }
    }

    pub(super) fn get(&self, param_name: &str) -> Option<HttpMultipartPartKind> {
        self.kinds.get(param_name).copied()
    }

    pub(super) fn field_ts_type(
        &self,
        param_name: &str,
        byte_body_param: Option<&str>,
    ) -> Option<TsType> {
        let part_kind = self.get(param_name);
        if byte_body_param == Some(param_name) || part_kind == Some(HttpMultipartPartKind::Binary) {
            Some(TsType::Primitive("Uint8Array".into()))
        } else if part_kind == Some(HttpMultipartPartKind::BinaryList) {
            Some(TsType::Sequence(Box::new(TsType::Primitive(
                "Uint8Array".into(),
            ))))
        } else {
            None
        }
    }

    pub(super) fn field_zod_schema(
        &self,
        param_name: &str,
        ty: &hir::TypeSpec,
        byte_body_param: Option<&str>,
        aliases: (&TextAliases, &[String]),
    ) -> Option<RestZodSchema> {
        let (text_aliases, module_path) = aliases;
        let part_kind = self.get(param_name);
        if byte_body_param == Some(param_name) || part_kind == Some(HttpMultipartPartKind::Binary) {
            let max = match text_aliases.expand(ty, module_path) {
                hir::TypeSpec::SequenceType(sequence) => sequence
                    .len
                    .as_ref()
                    .and_then(|bound| hir::const_expr_to_i64(&bound.0)),
                _ => None,
            };
            return Some(RestZodSchema::byte_buffer(max));
        }
        if part_kind == Some(HttpMultipartPartKind::BinaryList) {
            let (inner_max, outer_max) = match text_aliases.expand(ty, module_path) {
                hir::TypeSpec::SequenceType(outer) => {
                    let outer_max = outer
                        .len
                        .as_ref()
                        .and_then(|bound| hir::const_expr_to_i64(&bound.0));
                    let inner_max = match text_aliases.expand(&outer.ty, module_path) {
                        hir::TypeSpec::SequenceType(inner) => inner
                            .len
                            .as_ref()
                            .and_then(|bound| hir::const_expr_to_i64(&bound.0)),
                        _ => None,
                    };
                    (inner_max, outer_max)
                }
                _ => (None, None),
            };
            return Some(RestZodSchema::byte_buffer_list(inner_max, outer_max));
        }
        None
    }
}
